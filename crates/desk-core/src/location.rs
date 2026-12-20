use std::{env, path::PathBuf};
#[derive(Clone)]
pub struct Location {
    pub control: PathBuf,
    pub grid_dir: PathBuf,
    pub state: PathBuf,
}

pub fn location() -> Location {
    let home = PathBuf::from(env::var_os("HOME").expect("HOME"));
    #[cfg(target_os = "macos")]
    let (grid_dir, state) = {
        let root = home.join("Library/Application Support/ptyra");
        (root.clone(), root)
    };
    #[cfg(not(target_os = "macos"))]
    let (grid_dir, state) = (
        env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() })))
            .join("ptyra"),
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".local/state"))
            .join("ptyra"),
    );
    Location {
        control: grid_dir.join("ptyra.sock"),
        grid_dir,
        state,
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Borders {
    Legacy([Option<String>; 6]),
    Profiles {
        active: usize,
        profiles: Vec<BorderProfile>,
        #[serde(default)]
        layout: Option<[String; 3]>,
        #[serde(default)]
        providers: Vec<Provider>,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Provider {
    name: String,
    base: String,
    models: String,
    #[serde(default)]
    saved: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BorderProfile {
    name: String,
    // Four states per pane, then navigator and history.
    colors: [String; 18],
}

impl Location {
    pub fn borders(&self, save: Option<Borders>) -> std::io::Result<Borders> {
        use std::{
            fs,
            io::{Error, ErrorKind, Write},
            os::unix::fs::OpenOptionsExt,
        };
        let path = self.state.join("borders.json");
        let writing = save.is_some();
        let colors: Borders = match save {
            Some(colors) => colors,
            None => match fs::read(&path) {
                Ok(bytes) => serde_json::from_slice(&bytes)?,
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    return Ok(Borders::Legacy(Default::default()))
                }
                Err(e) => return Err(e),
            },
        };
        let values: Vec<_> = match &colors {
            Borders::Legacy(old) => old.iter().flatten().collect(),
            Borders::Profiles {
                active, profiles, ..
            } => {
                let mut names = std::collections::HashSet::new();
                if *active >= profiles.len()
                    || profiles
                        .iter()
                        .any(|p| p.name.trim().is_empty() || !names.insert(p.name.trim()))
                {
                    return Err(Error::new(ErrorKind::InvalidData, "Invalid border profile"));
                }
                profiles.iter().flat_map(|p| &p.colors).collect()
            }
        };
        for color in values {
            if color.len() != 7
                || !color.starts_with('#')
                || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(Error::new(ErrorKind::InvalidData, "Invalid border color"));
            }
        }
        if writing {
            let tmp = self
                .state
                .join(format!("borders.{}.tmp", std::process::id()));
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            if let Err(e) = file
                .write_all(&serde_json::to_vec(&colors)?)
                .and_then(|_| fs::rename(&tmp, path))
            {
                let _ = fs::remove_file(tmp);
                return Err(e);
            }
        }
        Ok(colors)
    }
}
