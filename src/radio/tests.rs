// Exercise the real discovery and Pair messages on a private D-Bus. No BlueZ
// daemon, host bus, controller or external Bluetooth device is involved.
use super::*;
use crate::{Id, Transport};
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};
use zbus::fdo::ObjectManager;

// The GPUI test uses a disposable peer and a synthetic six-digit code. The
// interactive sample cannot start discovery or reach this prompt.
pub(super) fn simulate_pairing(
    device: Device,
    rx: Receiver<(Nearby, bool)>,
    out: async_channel::Sender<Event>,
) {
    let peer = Nearby {
        address: device.id.address,
        name: device.label(),
        same_name: true,
        path: format!("{HCI}/dev_1"),
    };
    let _ = out.send_blocking(Event::Results(vec![peer.clone()]));
    let Ok((selected, manual)) = rx.recv() else { return };
    if peer != selected {
        return;
    }
    if manual {
        let (request, answer) = Prompt::fixture(&peer);
        let _ = out.send_blocking(Event::Pin(request));
        if !answer.recv_blocking().is_ok_and(|v| v.as_str() == "072615") {
            let _ = out.send_blocking(Event::Ended("Pairing canceled".into()));
            return;
        }
    }
    let _ = out.send_blocking(Event::Paired);
}

#[derive(Default, Clone)]
struct Log(Arc<Mutex<Vec<&'static str>>>);

impl Log {
    fn push(&self, item: &'static str) {
        self.0.lock().unwrap().push(item);
    }
}

struct Adapter(Log);
const RADIO: &str = "02:10:20:30:40:50";
const HCI: &str = "/org/bluez/hci2";

#[zbus::interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn address(&self) -> &str {
        RADIO
    }

    #[zbus(property)]
    fn powered(&self) -> bool {
        true
    }

    fn start_discovery(&self) {
        self.0.push("start");
    }
    fn stop_discovery(&self) {
        self.0.push("stop");
    }
}

struct Peer {
    name: &'static str,
    address: &'static str,
    bonded: bool,
    log: Log,
}

#[zbus::interface(name = "org.bluez.Device1")]
impl Peer {
    #[zbus(property)]
    fn address(&self) -> &str {
        self.address
    }

    #[zbus(property)]
    fn name(&self) -> &str {
        self.name
    }

    #[zbus(property)]
    fn paired(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn bonded(&self) -> bool {
        self.bonded
    }

    #[zbus(property, name = "RSSI")]
    fn rssi(&self) -> i16 {
        -56
    }

    #[zbus(property)]
    fn adapter(&self) -> ObjectPath<'_> {
        ObjectPath::try_from(HCI).unwrap()
    }

    fn pair(&self) {
        self.log.push(self.address);
    }
}

struct Bus(Child);
impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn setup() -> Result<(Bus, Connection, Connection, Log, Device)> {
    let mut bus = Bus(Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address=1", "--nopidfile", "--nosyslog"])
        .stdout(Stdio::piped())
        .spawn()?);
    let mut endpoint = String::new();
    BufReader::new(bus.0.stdout.take().unwrap()).read_line(&mut endpoint)?;
    let log = Log::default();
    let mut server =
        Builder::address(endpoint.trim())?.name(BLUEZ)?.serve_at(HCI, Adapter(log.clone()))?;
    for (index, address, bonded) in [
        (1, "C2:00:00:00:00:01", false),
        (2, "47:00:00:00:00:02", false),
        (3, "C2:00:00:00:00:03", true),
    ] {
        server = server.serve_at(
            format!("{HCI}/dev_{index}"),
            Peer { name: "Mouse", address, bonded, log: log.clone() },
        )?;
    }
    let server = server.serve_at("/", ObjectManager)?.build()?;
    let client = Builder::address(endpoint.trim())?.method_timeout(Duration::from_secs(3)).build()?;
    let device = Device {
        id: Id { adapter: RADIO.parse().unwrap(), address: "C2:00:00:00:00:01".parse().unwrap() },
        name: "Mouse".into(),
        problem: None,
        import_issue: None,
        settings: Default::default(),
        icon: None,
        transport: Transport::LowEnergy,
    };
    Ok((bus, server, client, log, device))
}

#[test]
fn private_bus_pairs_only_the_selected_nearby_device() -> Result<()> {
    let (_bus, _server, client, log, device) = setup()?;
    let (tx, rx) = mpsc::channel();
    let (out, events) = async_channel::unbounded();
    let worker = thread::spawn(move || run(client, device, rx, &out));
    let Event::Results(items) = events.recv_blocking()? else { panic!("no peer list") };
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|item| item.same_name));
    assert_eq!(items[0].address.to_string(), "C2:00:00:00:00:01");
    assert_eq!(log.0.lock().unwrap().as_slice(), ["start"]);
    tx.send((items[1].clone(), false))?;
    worker.join().unwrap()?;
    assert!(matches!(events.recv_blocking()?, Event::Paired));
    assert_eq!(log.0.lock().unwrap().as_slice(), ["start", "47:00:00:00:00:02", "stop"]);
    Ok(())
}

#[test]
fn cancellation_and_lost_device_never_pair_or_stop_another_client() -> Result<()> {
    let (_bus, server, client, log, mut device) = setup()?;
    let (tx, rx) = mpsc::channel();
    let (out, _events) = async_channel::unbounded();
    drop(tx);
    run(client.clone(), device.clone(), rx, &out)?;
    assert_eq!(log.0.lock().unwrap().as_slice(), ["start", "stop"]);

    let (tx, rx) = mpsc::channel();
    let (out, events) = async_channel::unbounded();
    let worker = thread::spawn({
        let device = device.clone();
        let client = client.clone();
        move || run(client, device, rx, &out)
    });
    let Event::Results(items) = events.recv_blocking()? else { panic!("no peer list") };
    server.object_server().remove::<Peer, _>(items[0].path.as_str())?;
    tx.send((items[0].clone(), false))?;
    assert_eq!(worker.join().unwrap().unwrap_err().to_string(), CHANGED);

    device.id.adapter = "02:10:20:30:40:51".parse().unwrap();
    let (_, rx) = mpsc::channel();
    let (out, _) = async_channel::unbounded();
    assert_eq!(run(client, device, rx, &out).unwrap_err().to_string(), NO_RADIO);
    assert_eq!(log.0.lock().unwrap().as_slice(), ["start", "stop", "start", "stop"]);
    Ok(())
}

#[test]
fn new_device_without_signal_data_is_visible_but_stale_cached_peers_are_not() -> Result<()> {
    let (_bus, _server, client, _log, device) = setup()?;
    let manager = ObjectManagerProxy::builder(&client).destination(BLUEZ)?.path("/")?.build()?;
    let mut objects = manager.get_managed_objects()?;
    let mut cached: HashSet<_> = objects.keys().cloned().collect();
    for interfaces in objects.values_mut() {
        if let Some(props) = interfaces.get_mut(DEVICE) {
            props.remove("RSSI");
        }
    }
    assert!(candidates(&objects, &device, HCI, &cached)?.is_empty());
    cached.retain(|path| !path.as_str().ends_with("/dev_2"));
    let visible = candidates(&objects, &device, HCI, &cached)?;
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].address.to_string(), "47:00:00:00:00:02");
    Ok(())
}

#[test]
fn import_confirmation_requires_the_saved_address_and_adapter_without_scanning() -> Result<()> {
    let (_bus, _server, client, log, device) = setup()?;
    let mut id = device.id;
    assert!(!check_loaded(&client, &[id], Duration::ZERO)?);
    id.address = "C2:00:00:00:00:03".parse().unwrap();
    assert!(check_loaded(&client, &[id], Duration::ZERO)?);
    assert!(!check_loaded(&client, &[id, device.id], Duration::ZERO)?);
    id.adapter = "02:10:20:30:40:51".parse().unwrap();
    assert!(!check_loaded(&client, &[id], Duration::ZERO)?);
    assert!(log.0.lock().unwrap().is_empty());
    Ok(())
}

struct TestManager(Log);

#[zbus::interface(name = "org.bluez.AgentManager1")]
impl TestManager {
    fn register_agent(&self, path: ObjectPath<'_>, capability: &str) {
        assert_eq!(path.as_str(), "/nz/jmw/Keyway/Pairing");
        assert_eq!(capability, "KeyboardOnly");
        self.0.push("register");
    }
    fn unregister_agent(&self, path: ObjectPath<'_>) {
        assert_eq!(path.as_str(), "/nz/jmw/Keyway/Pairing");
        self.0.push("unregister");
    }
}

#[test]
fn the_pin_agent_is_bound_to_one_device_one_daemon_and_one_reply() -> Result<()> {
    let (_bus, server, client, log, device) = setup()?;
    server.object_server().at("/org/bluez", TestManager(log.clone()))?;
    let selected = Nearby {
        address: device.id.address,
        name: device.label(),
        same_name: true,
        path: format!("{HCI}/dev_1"),
    };
    let destination = client.unique_name().unwrap().to_owned();
    let owner = server.unique_name().unwrap().to_owned();
    for numeric in [false, true] {
        let (tx, rx) = async_channel::unbounded();
        let registration = pin::Registration::start(&client, owner.as_str(), &selected, &tx)?;
        let agent =
            Proxy::new(&server, destination.clone(), "/nz/jmw/Keyway/Pairing", "org.bluez.Agent1")?;
        let impostor =
            Proxy::new(&client, destination.clone(), "/nz/jmw/Keyway/Pairing", "org.bluez.Agent1")?;
        let path = ObjectPath::try_from(selected.path.as_str())?;
        let wrong = ObjectPath::try_from("/org/bluez/hci2/dev_2")?;
        assert!(impostor.call::<_, _, String>("RequestPinCode", &(path.clone(),)).is_err());
        assert!(agent.call::<_, _, String>("RequestPinCode", &(wrong,)).is_err());
        assert!(rx.is_empty());
        let answer = thread::spawn(move || {
            let Event::Pin(prompt) = rx.recv_blocking().unwrap() else { panic!("missing request") };
            assert_eq!(prompt.numeric, numeric);
            assert!(
                !prompt.accepts("")
                    && !prompt.accepts("code\n")
                    && !prompt.accepts("12345678901234567")
            );
            assert_eq!(prompt.accepts("X5"), !numeric);
            assert_eq!(prompt.accepts("1234567"), !numeric);
            prompt.respond(zeroize::Zeroizing::new(if numeric { "001234" } else { "0qA9" }.to_owned()));
        });
        if numeric {
            assert_eq!(agent.call::<_, _, u32>("RequestPasskey", &(path.clone(),))?, 1234);
        } else {
            assert_eq!(agent.call::<_, _, String>("RequestPinCode", &(path.clone(),))?, "0qA9");
        }
        answer.join().unwrap();
        assert!(agent.call::<_, _, u32>("RequestPasskey", &(path.clone(),)).is_err());
        drop(registration);
        assert!(agent.call::<_, _, String>("RequestPinCode", &(path,)).is_err());
    }
    assert_eq!(log.0.lock().unwrap().as_slice(), ["register", "unregister", "register", "unregister"]);
    Ok(())
}

#[test]
fn canceling_a_pin_request_does_not_leave_a_daemon_prompt_pending() -> Result<()> {
    let (_bus, server, client, log, device) = setup()?;
    server.object_server().at("/org/bluez", TestManager(log))?;
    let selected = Nearby {
        address: device.id.address,
        name: device.label(),
        same_name: true,
        path: format!("{HCI}/dev_1"),
    };
    let destination = client.unique_name().unwrap().to_owned();
    let owner = server.unique_name().unwrap().to_owned();
    for cancel in [true, false] {
        let (tx, rx) = async_channel::unbounded();
        let registration = pin::Registration::start(&client, owner.as_str(), &selected, &tx)?;
        let agent =
            Proxy::new(&server, destination.clone(), "/nz/jmw/Keyway/Pairing", "org.bluez.Agent1")?;
        let request = thread::spawn({
            let agent = agent.clone();
            move || {
                agent.call::<_, _, String>(
                    "RequestPinCode",
                    &(ObjectPath::try_from("/org/bluez/hci2/dev_1").unwrap(),),
                )
            }
        });
        let Event::Pin(prompt) = rx.recv_blocking()? else { panic!("missing PIN") };
        if cancel {
            agent.call::<_, _, ()>("Cancel", &())?;
            prompt.respond(zeroize::Zeroizing::new("112233".to_owned()));
        } else {
            drop(prompt);
        }
        assert!(request.join().unwrap().is_err());
        drop(registration);
    }
    Ok(())
}
