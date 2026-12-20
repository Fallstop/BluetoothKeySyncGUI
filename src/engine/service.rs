use anyhow::{Result, bail, ensure};
use std::{
    io,
    path::Path,
    process::{Command, Output},
};

type Run = Box<dyn Fn(&[&str]) -> io::Result<Output> + Send + Sync>;

pub(super) enum Controller {
    Systemd(Run),
    OpenRc(Run),
    #[cfg(test)]
    Offline,
}

impl Controller {
    pub fn detect() -> Self {
        if Path::new("/run/openrc").is_dir() && !Path::new("/run/systemd/system").is_dir() {
            Self::OpenRc(Box::new(|args| Command::new("/sbin/rc-service").args(args).output()))
        } else {
            Self::Systemd(Box::new(|args| Command::new("/usr/bin/systemctl").args(args).output()))
        }
    }

    fn running(&self) -> Result<bool> {
        match self {
            Self::Systemd(command) => {
                let output =
                    command(&["show", "-p", "LoadState", "-p", "ActiveState", "bluetooth.service"])?;
                let properties = String::from_utf8_lossy(&output.stdout);
                if output.status.success() && properties.lines().any(|line| line == "LoadState=loaded")
                {
                    if properties.lines().any(|line| line == "ActiveState=active") {
                        return Ok(true);
                    }
                    if properties.lines().any(|line| line == "ActiveState=inactive") {
                        return Ok(false);
                    }
                }
            }
            Self::OpenRc(command) => match command(&["bluetooth", "status"])?.status.code() {
                Some(0) => return Ok(true),
                Some(3) => return Ok(false),
                _ => {}
            },
            #[cfg(test)]
            Self::Offline => return Ok(false),
        }
        bail!("Check the Bluetooth service and try again.")
    }

    fn set(&self, start: bool) -> Result<()> {
        let action = if start { "start" } else { "stop" };
        let result = match self {
            Self::Systemd(command) => command(&[action, "bluetooth.service"])?,
            Self::OpenRc(command) => command(&["bluetooth", action])?,
            #[cfg(test)]
            Self::Offline => return Ok(()),
        };
        ensure!(result.status.success() && self.running()? == start, "Could not {action} Bluetooth.");
        Ok(())
    }

    pub fn pause(&self, needed: bool) -> Result<Guard<'_>> {
        if !needed || !self.running()? {
            return Ok(Guard(None));
        }
        let guard = Guard(Some(self));
        self.set(false)?;
        Ok(guard)
    }

    pub fn verify_paused(&self) -> Result<()> {
        ensure!(
            !self.running()?,
            "Bluetooth restarted during preparation. Close Bluetooth settings and try again."
        );
        Ok(())
    }
}

pub(super) struct Guard<'a>(Option<&'a Controller>);

impl Guard<'_> {
    pub fn resume(mut self) -> Option<String> {
        self.0
            .take()?
            .set(true)
            .err()
            .map(|_| "Start the Bluetooth service manually to reconnect your devices.".to_owned())
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        if let Some(controller) = self.0.take() {
            let _ = controller.set(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::process::ExitStatusExt,
        process::ExitStatus,
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    struct State {
        active: &'static str,
        actions: Vec<&'static str>,
        fail_start: bool,
        fail_stop: bool,
    }

    fn output(code: i32, stdout: String) -> Output {
        Output { status: ExitStatus::from_raw(code << 8), stdout: stdout.into_bytes(), stderr: vec![] }
    }

    fn fixture(systemd: bool) -> (Controller, Arc<Mutex<State>>) {
        let state = Arc::new(Mutex::new(State::default()));
        let inner = state.clone();
        let run: Run = Box::new(move |args| {
            let mut state = inner.lock().unwrap();
            let action = match (systemd, args) {
                (true, ["show", "-p", "LoadState", "-p", "ActiveState", "bluetooth.service"]) => {
                    return Ok(output(0, format!("LoadState=loaded\nActiveState={}\n", state.active)));
                }
                (false, ["bluetooth", "status"]) => {
                    let status = match state.active {
                        "active" => 0,
                        "inactive" => 3,
                        _ => 1,
                    };
                    return Ok(output(status, String::new()));
                }
                (true, [action, "bluetooth.service"]) | (false, ["bluetooth", action]) => *action,
                _ => panic!("Unexpected service command {args:?}"),
            };
            let failed = match action {
                "start" => {
                    state.actions.push("start");
                    if !state.fail_start {
                        state.active = "active";
                    }
                    state.fail_start
                }
                "stop" => {
                    state.actions.push("stop");
                    state.active = "inactive";
                    state.fail_stop
                }
                _ => panic!("Unexpected service action {action}"),
            };
            Ok(output(i32::from(failed), String::new()))
        });
        let control = if systemd { Controller::Systemd(run) } else { Controller::OpenRc(run) };
        (control, state)
    }

    #[test]
    fn only_restores_a_service_the_app_stopped() -> Result<()> {
        for systemd in [true, false] {
            let (control, state) = fixture(systemd);
            drop(control.pause(false)?);
            state.lock().unwrap().active = "inactive";
            drop(control.pause(true)?);
            state.lock().unwrap().active = "starting";
            assert!(control.pause(true).is_err());
            assert!(state.lock().unwrap().actions.is_empty());
            state.lock().unwrap().active = "active";
            let guard = control.pause(true)?;
            control.verify_paused()?;
            assert!(guard.resume().is_none());
            assert!(control.running()?);
            assert!(control.verify_paused().is_err());
            assert_eq!(state.lock().unwrap().actions, ["stop", "start"]);
        }
        Ok(())
    }

    #[test]
    fn stop_errors_and_early_returns_resume_bluetooth_and_restart_failures_are_visible() -> Result<()> {
        for systemd in [true, false] {
            let (control, state) = fixture(systemd);
            state.lock().unwrap().active = "active";
            state.lock().unwrap().fail_stop = true;
            assert!(control.pause(true).is_err());
            assert!(control.running()?);
            state.lock().unwrap().fail_stop = false;
            drop(control.pause(true)?);
            assert!(control.running()?);
            state.lock().unwrap().fail_start = true;
            assert!(control.pause(true)?.resume().is_some());
            assert!(!control.running()?);
        }
        Ok(())
    }
}
