//! One desktop-owned D-Bus connection per search. Dropping the command
//! sender stops this client's discovery session, leaving other clients alone.
use std::{
    collections::{HashMap, HashSet},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};

use crate::{Address, Device, Id};
mod pin;
use anyhow::{Context, Result, bail, ensure};
pub(crate) use pin::Prompt;
use zbus::{
    blocking::{
        Connection, Proxy,
        connection::Builder,
        fdo::{DBusProxy, ObjectManagerProxy},
    },
    fdo::ManagedObjects,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue},
};

const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BLUEZ: &str = "org.bluez";
const CHANGED: &str = "The device changed or left pairing mode. Find devices again.";
const NO_RADIO: &str = "Turn on the same Bluetooth adapter you used in Windows, then try again.";
const NO_AGENT: &str = "Check pairing mode and approve the Bluetooth prompt on your desktop.";
type Properties = HashMap<String, OwnedValue>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Nearby {
    pub address: Address,
    pub name: String,
    pub same_name: bool,
    path: String,
}

pub(crate) enum Event {
    Results(Vec<Nearby>),
    Pin(Prompt),
    Paired,
    Ended(String),
}

pub(crate) struct Search {
    tx: mpsc::Sender<(Nearby, bool)>,
    pub items: Vec<Nearby>,
    pub selected: Option<Nearby>,
}

impl Search {
    pub fn start(device: Device) -> Result<(Self, async_channel::Receiver<Event>)> {
        let (tx, rx) = mpsc::channel();
        let (send, receive) = async_channel::unbounded();
        thread::Builder::new().name("pairing".into()).spawn(move || {
            #[cfg(test)]
            if std::env::var_os("BKS_UI_TEST_DIR").is_some() {
                tests::simulate_pairing(device, rx, send);
                return;
            }
            let result = Builder::system()
                .and_then(|builder| builder.method_timeout(Duration::from_secs(110)).build())
                .context("Cannot contact Bluetooth. Check that BlueZ is running.")
                .and_then(|bus| run(bus, device, rx, &send));
            if let Err(error) = result {
                let _ = send.send_blocking(Event::Ended(error.to_string()));
            }
        })?;
        Ok((Self { tx, items: Vec::new(), selected: None }, receive))
    }

    pub fn pair(&self, pin: bool) -> Result<()> {
        let selected = self.selected.clone().context("Select the accessory you want to pair.")?;
        ensure!(self.items.contains(&selected), CHANGED);
        self.tx.send((selected, pin)).context(CHANGED)
    }
}

fn text<'a>(properties: &'a Properties, name: &str) -> Option<&'a str> {
    properties.get(name).and_then(|v| <&str>::try_from(v).ok())
}

fn flag(properties: &Properties, key: &str) -> Option<bool> {
    properties.get(key).and_then(|v| bool::try_from(v).ok())
}

fn saved(devices: &ManagedObjects, expected: Id) -> bool {
    devices.values().any(|interfaces| {
        let Some(peer) = interfaces.get(DEVICE) else { return false };
        let Some(owner) = peer.get("Adapter").and_then(|v| <&ObjectPath>::try_from(v).ok()) else {
            return false;
        };
        let Some(adapter) = devices
            .iter()
            .find(|(path, _)| path.as_str() == owner.as_str())
            .and_then(|(_, interfaces)| interfaces.get(ADAPTER))
        else {
            return false;
        };
        text(adapter, "Address").and_then(|v| v.parse().ok()) == Some(expected.adapter)
            && text(peer, "Address").and_then(|v| v.parse().ok()) == Some(expected.address)
            && flag(peer, "Bonded").or_else(|| flag(peer, "Paired")) == Some(true)
    })
}

fn check_loaded(bus: &Connection, expected: &[Id], timeout: Duration) -> Result<bool> {
    // Address the daemon by its unique name so the check cannot activate
    // bluetoothd on a system where the service was intentionally stopped.
    let owner = DBusProxy::new(bus)?.get_name_owner(BLUEZ.try_into()?)?;
    let manager = ObjectManagerProxy::builder(bus).destination(owner)?.path("/")?.build()?;
    let start = Instant::now();
    loop {
        let devices = manager.get_managed_objects()?;
        if expected.iter().all(|id| saved(&devices, *id)) {
            return Ok(true);
        }
        if start.elapsed() >= timeout {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(150));
    }
}

#[cfg(test)]
pub(crate) fn loaded(expected: &[Id]) -> bool {
    !expected.is_empty()
}

#[cfg(not(test))]
pub(crate) fn loaded(expected: &[Id]) -> bool {
    Builder::system()
        .and_then(|builder| builder.method_timeout(Duration::from_secs(2)).build())
        .is_ok_and(|bus| check_loaded(&bus, expected, Duration::from_secs(3)).unwrap_or(false))
}

fn radio(devices: &ManagedObjects, expected: Address) -> Result<String> {
    let mut matched = devices.iter().filter_map(|(path, interfaces)| {
        let properties = interfaces.get(ADAPTER)?;
        let address = text(properties, "Address")?.parse::<Address>().ok()?;
        (address == expected && flag(properties, "Powered") == Some(true)).then(|| path.to_string())
    });
    let path = matched.next().context(NO_RADIO)?;
    ensure!(matched.next().is_none(), "More than one radio has this address. Check your adapters.");
    Ok(path)
}

fn candidates(
    devices: &ManagedObjects,
    device: &Device,
    adapter: &str,
    cached: &HashSet<OwnedObjectPath>,
) -> Result<Vec<Nearby>> {
    ensure!(radio(devices, device.id.adapter)? == adapter, NO_RADIO);
    let mut items = Vec::new();
    for (path, interfaces) in devices {
        let Some(fields) = interfaces.get(DEVICE) else { continue };
        let owner = fields.get("Adapter").and_then(|v| <&ObjectPath>::try_from(v).ok());
        if owner.is_none_or(|p| p.as_str() != adapter)
            || flag(fields, "Paired") != Some(false)
            || flag(fields, "Bonded") == Some(true)
            || flag(fields, "Blocked") == Some(true)
            // RSSI is optional. Freshly created device objects are valid
            // candidates even on controllers without a signal reading.
            || (!fields.contains_key("RSSI") && cached.contains(path))
        {
            continue;
        }
        let Some(address) = text(fields, "Address").and_then(|a| a.parse::<Address>().ok()) else {
            continue;
        };
        let name = text(fields, "Name").or_else(|| text(fields, "Alias")).unwrap_or("");
        let name = crate::clean_name(name);
        let same_name = !name.is_empty() && name.eq_ignore_ascii_case(&device.name);
        if name.is_empty() && address != device.id.address {
            continue;
        }
        items.push(Nearby { address, name, same_name, path: path.to_string() });
    }
    items.sort_by_key(|p| (p.address != device.id.address, !p.same_name, p.address));
    items.truncate(60);
    Ok(items)
}

struct Discovery<'a>(Proxy<'a>);

impl Drop for Discovery<'_> {
    fn drop(&mut self) {
        let _ = self.0.call::<_, _, ()>("StopDiscovery", &());
    }
}

fn run(
    bus: Connection,
    device: Device,
    rx: Receiver<(Nearby, bool)>,
    out: &async_channel::Sender<Event>,
) -> Result<()> {
    let owner = DBusProxy::new(&bus)?.get_name_owner(BLUEZ.try_into()?).context(NO_RADIO)?;
    let manager = ObjectManagerProxy::builder(&bus).destination(owner.clone())?.path("/")?.build()?;
    let snapshot = || manager.get_managed_objects().context(NO_RADIO);
    let initial = snapshot()?;
    let adapter = radio(&initial, device.id.adapter)?;
    let cached = initial.into_keys().collect();
    let proxy = Proxy::new(&bus, owner.clone(), adapter.as_str(), ADAPTER)?;
    proxy
        .call::<_, _, ()>("StartDiscovery", &())
        .context("Cannot search. Turn on Bluetooth and try again.")?;
    let _scan = Discovery(proxy);
    let deadline = Instant::now() + Duration::from_secs(45);
    let mut last = Vec::new();
    loop {
        let items = candidates(&snapshot()?, &device, &adapter, &cached)?;
        if items != last {
            if out.send_blocking(Event::Results(items.clone())).is_err() {
                return Ok(());
            }
            last = items;
        }
        if Instant::now() >= deadline {
            bail!("Search ended. Put the device in pairing mode and try again.");
        }
        let (choice, manual) = match rx.recv_timeout(Duration::from_millis(800)) {
            Ok(choice) => choice,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        // Re-read object identity before asking this daemon to initiate pairing.
        ensure!(
            last.contains(&choice)
                && candidates(&snapshot()?, &device, &adapter, &cached)?.contains(&choice),
            CHANGED
        );
        let peer = Proxy::new(&bus, owner.clone(), choice.path.as_str(), DEVICE)?;
        let agent =
            manual.then(|| pin::Registration::start(&bus, owner.as_str(), &choice, out)).transpose()?;
        peer.call::<_, _, ()>("Pair", &()).map_err(|error| {
            let message = if let zbus::Error::MethodError(name, _, _) = &error {
                match name.as_str() {
                    "org.bluez.Error.AlreadyExists" => {
                        "Already paired. Refresh to compare the saved pairing."
                    }
                    "org.bluez.Error.InProgress" => {
                        "Pairing is already in progress. Finish it in Bluetooth settings."
                    }
                    "org.bluez.Error.AuthenticationCanceled" => "Pairing canceled. You can try again.",
                    "org.bluez.Error.AuthenticationRejected" => {
                        "Pairing was declined. Check the accessory and channel."
                    }
                    "org.bluez.Error.AuthenticationTimeout"
                    | "org.bluez.Error.ConnectionAttemptFailed" => {
                        "Could not reach the accessory. Put it back in pairing mode and try again."
                    }
                    "org.freedesktop.DBus.Error.UnknownObject" => CHANGED,
                    _ if manual => "Check the PIN or try system pairing.",
                    _ => NO_AGENT,
                }
            } else {
                NO_AGENT
            };
            anyhow::anyhow!(message)
        })?;
        // BlueZ may have replaced a temporary object with the saved identity.
        // The worker refresh checks for a real bond in the resulting store.
        drop(agent);
        drop(_scan);
        let _ = out.send_blocking(Event::Paired);
        return Ok(());
    }
}

/// Discovery sessions are short-lived. Obtain a current path and repeat all
/// the normal adapter, identity and availability checks at final confirmation.
pub(crate) fn pair_selected(
    device: Device,
    address: Address,
    expected_name: Option<&str>,
    manual: bool,
    prompt: &impl Fn(Prompt),
) -> Result<()> {
    let (mut search, events) = Search::start(device)?;
    let mut requested = false;
    while let Ok(event) = events.recv_blocking() {
        match event {
            Event::Results(items) if !requested => {
                let mut matching = items.iter().filter(|p| p.address == address);
                let Some(peer) = matching.next() else { continue };
                ensure!(
                    matching.next().is_none() && expected_name.is_none_or(|name| name == peer.name),
                    CHANGED
                );
                search.selected = Some(peer.clone());
                search.items = items;
                search.pair(manual)?;
                requested = true;
            }
            Event::Results(_) => {}
            Event::Pin(request) => prompt(request),
            Event::Paired => return Ok(()),
            Event::Ended(message) => bail!("{message}"),
        }
    }
    bail!(CHANGED)
}

#[cfg(test)]
mod tests;
