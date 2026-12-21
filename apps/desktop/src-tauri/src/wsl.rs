// WSL's redirected listing is traditionally UTF-16LE, or UTF-8 with WSL_UTF8.
pub fn distributions(bytes: &[u8]) -> Vec<String> {
    let listing = if bytes.contains(&0) {
        String::from_utf16_lossy(
            &bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    listing
        .lines()
        .filter_map(|line| {
            let row = line
                .trim_start_matches('\u{feff}')
                .trim()
                .trim_start_matches('*')
                .trim();
            let (rest, version) = row.rsplit_once(char::is_whitespace)?;
            if version != "2" {
                return None;
            }
            let (name, _) = rest.trim_end().rsplit_once(char::is_whitespace)?;
            let name = name.trim();
            (!name.is_empty()
                && !name.starts_with('-')
                && !matches!(name, "docker-desktop" | "docker-desktop-data"))
            .then(|| name.to_owned())
        })
        .collect()
}

#[cfg(windows)]
mod setup {
    use super::distributions;
    use desk_core::wsl::command;
    use std::{
        fs,
        io::{self, Error},
        process::Stdio,
    };
    use tauri::{AppHandle, Manager};

    pub fn list() -> io::Result<Vec<String>> {
        let out = command()?.args(["--list", "--verbose"]).output();
        match out {
            Ok(output) if output.status.success() => Ok(distributions(&output.stdout)),
            Ok(_) => Ok(vec![]),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e),
        }
    }

    pub fn installed(name: &str) -> io::Result<bool> {
        // EOF before the first request exits the bridge without starting a server.
        Ok(command()?
            .args(["-d", name, "--", "ptyra", "bridge"])
            .output()?
            .status
            .success())
    }

    pub fn install(app: &AppHandle, name: &str) -> io::Result<()> {
        let arch = command()?
            .args(["-d", name, "--exec", "/usr/bin/uname", "-m"])
            .output()?;
        let file = match String::from_utf8_lossy(&arch.stdout).trim() {
            "x86_64" => "ptyra-linux-x86_64.deb",
            "aarch64" => "ptyra-linux-aarch64.deb",
            _ => return Err(Error::other("Unsupported WSL architecture")),
        };
        let path = app.path().resource_dir().map_err(Error::other)?.join(file);
        let deb = fs::File::open(path).map_err(|_| Error::other(
            "This build has no bundled Linux package. Install the matching Ptyra .deb inside WSL and refresh."
        ))?;
        let script = r#"d=$(mktemp -d)
trap 'rm -rf "$d"' EXIT
cat > "$d/ptyra.deb"
export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y "$d/ptyra.deb""#;
        let mut child = command()?
            .args(["-d", name, "-u", "root", "--exec", "/bin/sh", "-ec", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let sent = io::copy(
            &mut io::BufReader::new(deb),
            &mut child.stdin.take().unwrap(),
        );
        let status = child.wait()?;
        sent?;
        if !status.success() || !installed(name)? {
            return Err(Error::other(
                "Installation failed. Check apt in the selected distribution, then refresh.",
            ));
        }
        Ok(())
    }
}
#[cfg(windows)]
pub use setup::*;

#[test]
fn lists_only_user_wsl2_distributions() {
    let text="  NAME       STATE         VERSION\r\n* My Ubuntu   Running      2\r\n  Debian   Stopped    1\r\n  docker-desktop   Running  2\r\n  Arch  Stopped  2\r\n";
    let wide: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    for input in [text.as_bytes(), wide.as_slice()] {
        assert_eq!(distributions(input), ["My Ubuntu", "Arch"]);
    }
}

#[cfg(windows)]
pub fn toast(title: &str, body: &str) -> windows::core::Result<()> {
    use windows::{
        core::HSTRING,
        Data::Xml::Dom::XmlDocument,
        UI::Notifications::{ToastNotification, ToastNotificationManager},
    };
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(
        "<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual></toast>",
    ))?;
    let fields = doc.GetElementsByTagName(&HSTRING::from("text"))?;
    for (i, text) in [title, body].into_iter().enumerate() {
        fields.Item(i as u32)?.SetInnerText(&HSTRING::from(text))?;
    }
    let toast = ToastNotification::CreateToastNotification(&doc)?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from("dev.ptyra.desktop"))?
        .Show(&toast)
}
