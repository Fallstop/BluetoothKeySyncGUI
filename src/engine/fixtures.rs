//! Synthetic, offline stores built only for tests.
use std::{
    fs::{DirBuilder, File, Permissions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
};

use anyhow::Result;
use regf_rs::{Hive, RegValue};
use tempfile::TempDir;

use super::{Controller, Engine, Site};
use crate::{Address, Transport};

const RADIO: &str = "021020304050";
const PARAMETERS: &str = r"ControlSet003\Services\BTHPORT\Parameters";

struct Sample {
    name: &'static str,
    icon: &'static str,
    transport: Transport,
    windows: Option<u8>,
    linux: Option<u8>,
    synced: bool,
}

const SAMPLES: &[Sample] = &[
    Sample {
        name: "MX Master 3S",
        icon: "input-mouse",
        transport: Transport::LowEnergy,
        windows: Some(1),
        linux: Some(1),
        synced: false,
    },
    Sample {
        name: "WH-1000XM5",
        icon: "audio-headphones",
        transport: Transport::Dual,
        windows: Some(2),
        linux: Some(2),
        synced: false,
    },
    Sample {
        name: "Keychron K2",
        icon: "input-keyboard",
        transport: Transport::Classic,
        windows: Some(3),
        linux: Some(3),
        synced: false,
    },
    Sample {
        name: "Xbox Wireless Controller",
        icon: "input-gaming",
        transport: Transport::LowEnergy,
        windows: Some(4),
        linux: Some(4),
        synced: true,
    },
    Sample {
        name: "Bose SoundLink",
        icon: "audio-speakers",
        transport: Transport::Classic,
        windows: None,
        linux: Some(5),
        synced: false,
    },
    Sample {
        name: "Surface Mouse",
        icon: "input-mouse",
        transport: Transport::LowEnergy,
        windows: Some(8),
        linux: None,
        synced: false,
    },
    Sample {
        name: "MX Keys Mini",
        icon: "input-keyboard",
        transport: Transport::LowEnergy,
        windows: Some(6),
        linux: Some(7),
        synced: false,
    },
];

fn registry() -> Result<Vec<u8>> {
    let mut hive = Hive::new_empty("SYSTEM");
    hive.create_key("Select")?;
    hive.set_value("Select", "Current", RegValue::Dword(3))?;
    hive.create_key(r"ControlSet001\Services\BTHPORT\Parameters\Keys")?;
    let controller = format!(r"{PARAMETERS}\Keys\{RADIO}");
    hive.create_key(&controller)?;
    for sample in SAMPLES {
        let Some(number) = sample.windows else { continue };
        let address = format!("c2b0341700{number:02x}");
        let device = format!(r"{PARAMETERS}\Devices\{address}");
        hive.create_key(&device)?;
        hive.set_value(&device, "Name", RegValue::Binary(sample.name.as_bytes().to_vec()))?;
        if sample.transport != Transport::LowEnergy {
            hive.set_value(&controller, &address, RegValue::Binary(vec![number; 16]))?;
        }
        if sample.transport != Transport::Classic {
            hive.set_value(&device, "LEAddressType", RegValue::Dword(1))?;
            let path = format!(r"{controller}\{address}");
            hive.create_key(&path)?;
            for (field, value) in [
                ("LTK", RegValue::Binary(vec![number + 20; 16])),
                ("IRK", RegValue::Binary(vec![number + 40; 16])),
                ("EDIV", RegValue::Dword(0)),
                ("ERand", RegValue::Qword(0)),
                ("KeyLength", RegValue::Dword(16)),
            ] {
                hive.set_value(&path, field, value)?;
            }
        }
    }
    Ok(hive.to_bytes())
}

fn info(sample: &Sample, number: u8) -> String {
    let n = if sample.synced { number } else { number + 80 };
    let mut text = format!(
        "[General]\nName={}\nIcon={}\nTrusted=true\nAddressType=static\n",
        sample.name, sample.icon
    );
    if sample.transport != Transport::LowEnergy {
        text.push_str(&format!(
            "\n[LinkKey]\nKey={}\nType=4\nPINLength=0\n",
            format!("{n:02X}").repeat(16)
        ));
    }
    if sample.transport != Transport::Classic {
        let key = format!("{:02X}", n + 20).repeat(16);
        let identity = format!("{:02X}", sample.windows.unwrap_or(n) + 40).repeat(16);
        text.push_str(&format!("\n[LongTermKey]\nKey={key}\nAuthenticated=2\nEncSize=16\nEDiv=0\nRand=0\n\n[IdentityResolvingKey]\nKey={identity}\n"));
    }
    text
}

pub(crate) fn create() -> Result<(Engine, TempDir)> {
    with_access(true)
}

pub(crate) fn with_access(write: bool) -> Result<(Engine, TempDir)> {
    let temp = tempfile::Builder::new().permissions(Permissions::from_mode(0o700)).tempdir()?;
    let path = temp.path().join("SYSTEM");
    let mut file = File::options().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    file.write_all(&registry()?)?;
    if !write {
        file = File::open(&path)?;
    }
    let root = temp.path().join("bluetooth");
    let radio = RADIO.parse::<Address>().expect("synthetic radio").to_string();
    for sample in SAMPLES {
        let Some(number) = sample.linux else { continue };
        let dir = root.join(&radio).join(format!("C2:B0:34:17:00:{number:02X}"));
        DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join("info"))?
            .write_all(info(sample, number).as_bytes())?;
    }
    let engine = Engine::open(Site {
        file,
        root,
        vault: temp.path().join("backups"),
        control: Controller::Offline,
    })?;
    Ok((engine, temp))
}
