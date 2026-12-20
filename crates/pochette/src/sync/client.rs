//! The app's side of syncing: starting the service, and asking it things over D-Bus.

use std::{
    io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use super::{INTERFACE, OBJECT_PATH, Status, bus_name};
use crate::i18n::tr;

/// How long the service may take to start.
const START_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", tr!("sync-no-bus", error = .0.to_string()))]
    Bus(#[from] zbus::Error),
    #[error("{}", tr!("sync-cannot-start", error = .0))]
    Start(String),
}

/// A link to the service, which starts it if it isn't running.
#[derive(Clone, Debug)]
pub struct Client {
    bus: zbus::Connection,
}

impl Client {
    pub async fn connect() -> Result<Self, Error> {
        Ok(Self {
            bus: zbus::Connection::session().await?,
        })
    }

    async fn is_running(&self) -> Result<bool, Error> {
        let dbus = zbus::fdo::DBusProxy::new(&self.bus).await?;
        Ok(dbus
            .name_has_owner(
                zbus::names::BusName::try_from(bus_name())
                    .expect("the service's name is a bus name"),
            )
            .await
            .map_err(zbus::Error::from)?)
    }

    /// Start the service, unless it's running. One of an older Pochette, as when the user
    /// updated it while the service ran, is stopped first, so that a new one takes over: it
    /// would otherwise run until the session ends, unable to do all the app asks of it.
    pub async fn start(&self) -> Result<(), Error> {
        if self.is_running().await? && (!self.is_older().await || !self.stop_older().await?) {
            return Ok(());
        }
        spawn().map_err(|err| Error::Start(err.to_string()))?;
        let started = tokio::time::Instant::now();
        while started.elapsed() < START_TIMEOUT {
            tokio::time::sleep(Duration::from_millis(100)).await;
            if self.is_running().await? {
                return Ok(());
            }
        }
        Err(Error::Start(tr!("sync-no-answer")))
    }

    /// Whether the service running is of an older Pochette than this one.
    async fn is_older(&self) -> bool {
        match self.call::<String>("Version", &()).await {
            Ok(version) => is_older(&version, env!("CARGO_PKG_VERSION")),
            // Those before 2.3.1 can't say.
            Err(err) => is_unknown_method(&err),
        }
    }

    /// Stop the older service running: whether it stopped.
    async fn stop_older(&self) -> Result<bool, Error> {
        tracing::info!("replacing an older sync service");
        match self.call::<()>("Quit", &()).await {
            // Those before 2.3.1 can't be asked: stopped by their process id instead, which an
            // app in Flatpak can't reach. There, it stops when the session ends.
            Err(err) if is_unknown_method(&err) => {
                if super::in_flatpak() || !self.kill().await {
                    tracing::info!("cannot stop the older sync service: it stops with the session");
                    return Ok(false);
                }
            }
            // It may go before it answers.
            Ok(()) | Err(_) => {}
        }
        let asked = tokio::time::Instant::now();
        while asked.elapsed() < START_TIMEOUT {
            if !self.is_running().await? {
                return Ok(true);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        tracing::warn!("the older sync service is still running");
        Ok(false)
    }

    /// Stop the service by its process id: whether it was told to. Only if it's Pochette, as
    /// any program could hold its name.
    async fn kill(&self) -> bool {
        let pid = async {
            let dbus = zbus::fdo::DBusProxy::new(&self.bus).await.ok()?;
            let name = zbus::names::BusName::try_from(bus_name()).ok()?;
            dbus.get_connection_unix_process_id(name).await.ok()
        }
        .await;
        let Some(pid) = pid
            .filter(|pid| is_pochette(*pid))
            .and_then(|pid| i32::try_from(pid).ok())
            .and_then(rustix::process::Pid::from_raw)
        else {
            return false;
        };
        rustix::process::kill_process(pid, rustix::process::Signal::TERM).is_ok()
    }

    async fn call<R>(
        &self,
        method: &str,
        body: &(impl serde::Serialize + zbus::zvariant::DynamicType),
    ) -> Result<R, Error>
    where
        R: serde::de::DeserializeOwned + zbus::zvariant::Type,
    {
        let reply = self
            .bus
            .call_method(Some(bus_name()), OBJECT_PATH, Some(INTERFACE), method, body)
            .await?;
        Ok(reply.body().deserialize()?)
    }

    pub async fn status(&self) -> Result<Status, Error> {
        let json: String = self.call("Status", &()).await?;
        serde_json::from_str(&json)
            .map_err(|err| Error::Start(format!("the service said something odd: {err}")))
    }

    pub async fn set_pairable(&self, pairable: bool) -> Result<(), Error> {
        self.call("SetPairable", &(pairable,)).await
    }

    pub async fn pair(&self, target: &str) -> Result<(), Error> {
        self.call("Pair", &(target,)).await
    }

    pub async fn answer_pairing(&self, accept: bool) -> Result<(), Error> {
        self.call("AnswerPairing", &(accept,)).await
    }

    pub async fn dismiss_pairing(&self) -> Result<(), Error> {
        self.call("DismissPairing", &()).await
    }

    pub async fn forget(&self, id: &str) -> Result<(), Error> {
        self.call("Forget", &(id,)).await
    }

    pub async fn sync_now(&self) -> Result<(), Error> {
        self.call("SyncNow", &()).await
    }

    /// Fetch album `album` from device `peer` into the library folder `library`: the status
    /// says how it goes.
    pub async fn fetch(&self, peer: &str, album: &str, library: &Path) -> Result<(), Error> {
        let library = library.to_string_lossy();
        self.call("Fetch", &(peer, album, library.as_ref())).await
    }

    /// Stop fetching album `album`, or forget it was.
    pub async fn dismiss_fetch(&self, album: &str) -> Result<(), Error> {
        self.call("DismissFetch", &(album,)).await
    }
}

/// Whether the call failed because the service doesn't have the method: one of an older
/// Pochette.
fn is_unknown_method(err: &Error) -> bool {
    match err {
        // As zbus reads D-Bus's own errors.
        Error::Bus(zbus::Error::FDO(err)) => matches!(**err, zbus::fdo::Error::UnknownMethod(_)),
        Error::Bus(zbus::Error::MethodError(name, _, _)) => {
            name.as_str() == "org.freedesktop.DBus.Error.UnknownMethod"
        }
        _ => false,
    }
}

/// Whether `version` comes before `than`, as 2.3.0 before 2.10.0.
fn is_older(version: &str, than: &str) -> bool {
    let numbers = |version: &str| -> Vec<u64> {
        version
            .split('.')
            .map(|number| number.parse().unwrap_or(0))
            .collect()
    };
    numbers(version) < numbers(than)
}

/// Whether the process `pid` runs Pochette, as far as Linux tells.
fn is_pochette(pid: u32) -> bool {
    std::fs::read_link(format!("/proc/{pid}/exe")).is_ok_and(|exe| {
        exe.file_name()
            .is_some_and(|name| name.to_string_lossy().contains("pochette"))
    })
}

/// Start the service, apart from the app: in its own process group, so that it stays when
/// the app's terminal closes, as it may run while the app is closed. In Flatpak, in a
/// sandbox of its own, which stays when the app's ends.
fn spawn() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = if super::in_flatpak() {
        let mut command = Command::new("flatpak-spawn");
        // The new sandbox starts with Flatpak's environment, not the app's.
        for var in ["POCHETTE_INSTANCE", "RUST_LOG"] {
            if let Some(value) = std::env::var_os(var) {
                let mut arg = std::ffi::OsString::from(format!("--env={var}="));
                arg.push(value);
                command.arg(arg);
            }
        }
        command.arg(exe);
        command
    } else {
        Command::new(exe)
    };
    let mut child = command
        .arg("--sync")
        .stdin(Stdio::null())
        .process_group(0)
        .spawn()?;
    // Reaped once it ends, as it may before the app does.
    std::thread::Builder::new()
        .name("sync-service".to_owned())
        .spawn(move || {
            let _ = child.wait();
        })?;
    Ok(())
}

/// Start the service if this device is paired with others, to sync while the app is open.
pub fn start_if_paired() {
    if !super::has_peers() {
        return;
    }
    relm4::spawn(async {
        let started = async { Client::connect().await?.start().await }.await;
        if let Err(err) = started {
            tracing::warn!("{err}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::is_older;

    #[test]
    fn tells_an_older_version() {
        assert!(is_older("2.3.0", "2.3.1"));
        assert!(is_older("2.3.0", "2.10.0"));
        assert!(is_older("1.9.9", "2.0.0"));
        assert!(!is_older("2.3.1", "2.3.1"));
        assert!(!is_older("2.4.0", "2.3.1"));
        assert!(!is_older("10.0.0", "9.9.9"));
    }
}
