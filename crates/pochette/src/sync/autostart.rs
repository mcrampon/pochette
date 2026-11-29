//! Starting the sync service with the user's session, so it syncs while Pochette is
//! closed: an XDG autostart entry, which the desktops that follow the standard start
//! (GNOME, KDE Plasma, Xfce, Cinnamon, MATE, LXQt…). The entry being there is the setting.
//! Inside Flatpak, the Background portal makes the session's entry.

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use relm4::gtk::glib;

fn path() -> PathBuf {
    glib::user_config_dir()
        .join("autostart")
        .join(format!("{}.Sync.desktop", crate::app_id()))
}

pub fn is_enabled() -> bool {
    path().exists()
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    write_entry(enabled)?;
    if super::in_flatpak() {
        relm4::spawn(async move {
            if let Err(err) = request_from_portal(enabled).await {
                tracing::warn!("cannot change whether the session starts syncing: {err}");
            }
        });
    }
    Ok(())
}

fn write_entry(enabled: bool) -> io::Result<()> {
    let path = path();
    if !enabled {
        return match fs::remove_file(&path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(
        &path,
        format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Pochette Sync\n\
             Comment=Shares your listening history with your other devices\n\
             Exec={} --sync\n\
             Icon={}\n\
             NoDisplay=true\n\
             Terminal=false\n\
             X-GNOME-Autostart-enabled=true\n",
            command(),
            crate::APP_ID,
        ),
    )
}

/// Ask the Background portal to start the service with the session, or not to: inside
/// Flatpak, the entry above stays in the sandbox, where the session doesn't look. The
/// portal writes the session's own, which starts `pochette --sync` in a new sandbox.
async fn request_from_portal(enabled: bool) -> zbus::Result<()> {
    use futures_util::StreamExt;

    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    let bus = zbus::Connection::session().await?;
    // The portal answers on a path made of this connection's name and a token of ours,
    // which must be listened to before asking, not to miss the answer.
    let token = format!("pochette_sync_{}", std::process::id());
    let sender = bus
        .unique_name()
        .map(|name| name.trim_start_matches(':').replace('.', "_"))
        .unwrap_or_default();
    let request = zbus::Proxy::new(
        &bus,
        PORTAL,
        format!("/org/freedesktop/portal/desktop/request/{sender}/{token}"),
        "org.freedesktop.portal.Request",
    )
    .await?;
    let mut responses = request.receive_signal("Response").await?;
    let options: std::collections::HashMap<&str, zbus::Variant<'_>> = [
        ("handle_token", zbus::Variant::from(token.as_str())),
        ("autostart", enabled.into()),
        ("commandline", vec!["pochette", "--sync"].into()),
        ("dbus-activatable", false.into()),
    ]
    .into();
    bus.call_method(
        Some(PORTAL),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Background"),
        "RequestBackground",
        &("", options),
    )
    .await?;
    let Some(response) = responses.next().await else {
        return Err(zbus::Error::Failure("the portal didn't answer".to_owned()));
    };
    let (code, results): (u32, std::collections::HashMap<String, zbus::OwnedVariant>) =
        response.body().deserialize()?;
    let autostart = results
        .get("autostart")
        .and_then(|value| bool::try_from(&**value).ok());
    if code != 0 || autostart != Some(enabled) {
        return Err(zbus::Error::Failure(
            "the desktop declined to run Pochette in the background".to_owned(),
        ));
    }
    Ok(())
}

/// How to start this Pochette: by its name, if that's what the user's `PATH` finds,
/// which keeps working once it's updated, else by its path.
fn command() -> String {
    let Ok(exe) = env::current_exe() else {
        return "pochette".to_owned();
    };
    // Packages may wrap it, as Nix does, in a script next to it.
    let found_on_path = env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|dir| {
            fs::canonicalize(dir.join("pochette"))
                .ok()
                .and_then(|found| found.parent().map(Path::to_path_buf))
                .is_some_and(|found| Some(found.as_path()) == exe.parent())
        })
    });
    if found_on_path {
        "pochette".to_owned()
    } else {
        quote(&exe.to_string_lossy())
    }
}

/// `path`, as an `Exec` key takes it.
fn quote(path: &str) -> String {
    if path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        return path.to_owned();
    }
    let mut quoted = String::from("\"");
    for c in path.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            // Once for the quotes, once for the desktop file's strings.
            quoted.push_str("\\\\");
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::quote;

    #[test]
    fn quotes_paths_for_exec() {
        assert_eq!(quote("/usr/bin/pochette"), "/usr/bin/pochette");
        assert_eq!(quote("/home/a b/pochette"), "\"/home/a b/pochette\"");
        assert_eq!(quote("/x$y/pochette"), "\"/x\\\\$y/pochette\"");
    }
}
