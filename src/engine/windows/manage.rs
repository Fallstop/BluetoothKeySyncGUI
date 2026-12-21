//! Changes are constrained to one adapter and one address. Windows owns
//! service discovery, its PnP tree and the controller's local identity.
use super::{Windows, find, number};
use crate::{
    Device, Id, Setting, Values, clean_name,
    engine::{
        bond::Bond,
        regf::{Editor, Field},
    },
};
use anyhow::{Context, Result, ensure};

const RADIO: &str = "Windows has no matching Bluetooth adapter. Use the same adapter on both systems.";
const COLLISION: &str = "Windows already has a record at this address. Check Bluetooth settings.";

impl Windows {
    pub(super) fn parameters(&self, service: &str) -> String {
        format!(r"ControlSet{:03}\Services\{service}\Parameters", self.control_set)
    }

    pub(super) fn controller_path(&self, id: Id, service: &str) -> String {
        format!(r"{}\Keys\{}", self.parameters(service), id.adapter.compact())
    }

    pub(in crate::engine) fn accepts(&self, id: Id, source: &Bond) -> Result<()> {
        let radio = self.radios.get(&id.adapter).context(RADIO)?;
        ensure!(radio.port || (radio.legacy && source.classic.is_none()), RADIO);
        ensure!(!self.slots.contains_key(&id), COLLISION);
        if let Some(le) = source.le.as_ref() {
            // Linux hci_find_ltk accepts a Secure Connections LTK in either
            // role. Some kernels report it as peripheral even on the initiator.
            // Legacy LTKs remain role-specific.
            let kind = le.auth.context("Missing LE security type.")?;
            ensure!(
                !source.peripheral_only || kind >= 2,
                "Windows needs the computer's central-role pairing for legacy Low Energy."
            );
            ensure!(
                kind < 2 || (le.ediv == 0 && le.rand == 0 && le.size == 16),
                "This pairing has inconsistent Secure Connections data."
            );
        }
        Ok(())
    }

    pub(in crate::engine) fn add(&self, editor: &mut Editor<'_>, id: Id, source: &Bond) -> Result<()> {
        self.accepts(id, source)?;
        let radio = self.radios.get(&id.adapter).context(RADIO)?;
        let address = id.address.compact();
        if let Some(classic) = &source.classic {
            let controller = self.controller_path(id, "BTHPORT");
            editor.values(&controller, &[Field::binary(&address, &classic.0)], None)?;
        }
        if let Some(le) = &source.le {
            let legacy = radio.legacy && !radio.port_le;
            let branch = if legacy { "BTHLE" } else { "BTHPORT" };
            let controller = self.controller_path(id, branch);
            let random = source.random.context("Missing LE address type.")?;
            let kind = le.auth.context("Missing LE security type.")?;
            let mut fields = vec![
                Field::binary("LTK", &le.key.0),
                Field::number("KeyLength", u32::from(le.size)),
                Field::number("EDIV", u32::from(le.ediv)),
                Field::large("ERand", le.rand),
            ];
            if let Some(identity) = &source.identity {
                fields.push(Field::binary("IRK", &identity.0));
            }
            if legacy {
                fields.push(Field::number("Authenticated", u32::from(kind & 1)));
            } else {
                // SMP bonding request, MITM and SC bits. Do not invent signing
                // counters, local identity material or other optional flags.
                fields.push(Field::number("AuthReq", 1 | (u32::from(kind) << 2)));
                fields.push(Field::large("Address", id.address.number()));
                fields.push(Field::number("AddressType", u32::from(random)));
            }
            editor.child(&controller, &address, true)?;
            editor.values(&format!(r"{controller}\{address}"), &fields, None)?;
        }
        self.cache_device(editor, id, source)
    }

    // Use the same defaults for a queued device and for the staged hive.
    fn cache_defaults(source: &Bond) -> Values {
        use Setting::*;
        let mut values = Values::new();
        let mut name = clean_name(&source.name);
        name.truncate(name.floor_char_boundary(248));
        if source.classic.is_some() {
            if !name.is_empty() {
                values.insert(Name, name.clone());
            }
            if let Some(class) = source.class {
                values.insert(Class, class.to_string());
            }
        }
        if source.le.is_some() {
            if !name.is_empty() {
                values.insert(LeName, name);
            }
            if let Some(code) = source.appearance {
                values.insert(Appearance, code.to_string());
            }
        }
        values
    }

    pub(in crate::engine) fn preview(&self, id: Id, source: &Bond) -> Device {
        let mut device = source.device(id);
        device.settings = self.cache.get(&id.address).map(|d| d.settings.clone()).unwrap_or_default();
        if !self.has_cache {
            device.settings.unavailable =
                Some("This Windows installation has no Bluetooth device cache.".into());
        } else if self.inventory.entries.keys().any(|entry| entry.address == id.address) {
            device.settings.unavailable =
                Some("Windows shares this name across multiple adapters.".into());
        } else {
            for (key, value) in Self::cache_defaults(source) {
                device.settings.values.entry(key).or_insert(value);
            }
        }
        device.name = [Setting::Name, Setting::FriendlyName, Setting::LeName]
            .into_iter()
            .find_map(|field| device.settings.values.get(&field))
            .cloned()
            .unwrap_or_default();
        device.icon = None;
        device
    }

    fn cache_device(&self, editor: &mut Editor<'_>, id: Id, source: &Bond) -> Result<()> {
        let parameters = self.parameters("BTHPORT");
        if editor.view().open(&parameters)?.is_none() {
            // Some older installations have only the separate LE service.
            return Ok(());
        }
        let devices = format!(r"{parameters}\Devices");
        let address = id.address.compact();
        let path = format!(r"{devices}\{address}");
        if editor.view().open(&devices)?.is_none() {
            editor.child(&parameters, "Devices", true)?;
        }
        if editor.view().open(&path)?.is_none() {
            editor.child(&devices, &address, true)?;
        }
        let view = editor.view();
        let cache = view.open(&path)?.context(COLLISION)?.values()?;
        let missing = |key| find(&cache, key).is_none();
        let mut fields = Vec::new();
        for (field, text) in Self::cache_defaults(source) {
            let key = super::preferences::label(field).context(COLLISION)?;
            if !missing(key) {
                continue;
            }
            let value = match field {
                Setting::Class | Setting::Appearance => Field::number(key, text.parse()?),
                _ => {
                    let mut name = text.into_bytes();
                    name.push(0);
                    Field::binary(key, &name)
                }
            };
            fields.push(value);
        }
        if source.le.is_some() {
            let random = u32::from(source.random.context("Missing LE address type.")?);
            if let Some(field) = find(&cache, "LEAddressType") {
                ensure!(number(field)? == random, COLLISION);
            } else {
                fields.push(Field::number("LEAddressType", random));
            }
        }
        if !fields.is_empty() {
            editor.values(&path, &fields, None)?;
        }
        Ok(())
    }

    pub(in crate::engine) fn remove(&self, editor: &mut Editor<'_>, id: Id) -> Result<()> {
        let address = id.address.compact();
        let mut removed = false;
        for service in ["BTHPORT", "BTHLE"] {
            let path = self.controller_path(id, service);
            let view = editor.view();
            let Some(node) = view.open(&path)? else { continue };
            let classic = find(&node.values()?, &address).is_some();
            let le = node.child(&address)?.is_some();
            if classic {
                editor.values(&path, &[], Some(&address))?;
            }
            if le {
                editor.child(&path, &address, false)?;
            }
            removed |= classic || le;
        }
        // The Devices cache is shared across radios and can hold independent
        // services. Only the selected controller's pairing belongs to us.
        ensure!(removed, "This Windows pairing is unavailable. Compare again.");
        Ok(())
    }
}
