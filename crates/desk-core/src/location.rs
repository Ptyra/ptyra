use std::path::PathBuf;
#[derive(Clone)]
pub struct Location {
    pub control: PathBuf,
    pub grid_dir: PathBuf,
    pub state: PathBuf,
}

pub fn location() -> Location {
    let grid_dir = ptyra::desktop_runtime_dir();
    #[cfg(target_os = "macos")]
    let state = grid_dir.clone();
    #[cfg(not(target_os = "macos"))]
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".local/state")
        })
        .join("ptyra");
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
