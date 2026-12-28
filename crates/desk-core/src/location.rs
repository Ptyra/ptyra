use std::path::PathBuf;
#[derive(Clone)]
pub struct Location {
    pub control: PathBuf,
    pub grid_dir: PathBuf,
    pub state: PathBuf,
}

#[cfg(windows)]
pub fn location() -> Location {
    let state =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("Ptyra");
    Location {
        control: state.join("distribution"),
        grid_dir: state.clone(),
        state,
    }
}

#[cfg(unix)]
pub fn location() -> Location {
    let grid_dir = ptyra::desktop_runtime_dir();
    let state = ptyra::desktop_state_dir();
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
        #[serde(default)]
        font: Option<Font>,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Font {
    family: String,
    size: u8,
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
                active,
                profiles,
                font,
                ..
            } => {
                if let Some(font) = font {
                    let family = font.family.trim();
                    if !(9..=32).contains(&font.size)
                        || family.is_empty()
                        || family.contains(['"', '\'', ';'])
                        || family.chars().any(|c| c.is_control())
                    {
                        return Err(Error::new(ErrorKind::InvalidData, "Invalid font"));
                    }
                }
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
            let mut options = fs::OpenOptions::new();
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            let mut file = options.write(true).create_new(true).open(&tmp)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn loc() -> Location {
        let state = std::env::temp_dir().join(format!(
            "ptyra-borders-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&state).unwrap();
        Location {
            control: state.join("ptyra.sock"),
            grid_dir: state.clone(),
            state,
        }
    }

    fn profile() -> serde_json::Value {
        json!({
            "active": 0,
            "profiles": [{"name": "Default", "colors": vec!["#112233"; 18]}],
        })
    }

    #[test]
    fn an_old_borders_file_without_font_still_loads() {
        let loc = loc();
        std::fs::write(loc.state.join("borders.json"), profile().to_string()).unwrap();
        let loaded = loc.borders(None).unwrap();
        match loaded {
            Borders::Profiles { font, .. } => assert!(font.is_none()),
            Borders::Legacy(_) => panic!("expected profiles"),
        }
        let _ = std::fs::remove_dir_all(loc.state);
    }

    #[test]
    fn a_bad_font_cannot_be_saved() {
        let loc = loc();
        for font in [
            json!({"family": "Menlo", "size": 8}),
            json!({"family": "Menlo", "size": 33}),
            json!({"family": "Menlo\";", "size": 13}),
            json!({"family": "Menlo;Mono", "size": 13}),
            json!({"family": "Menlo\nMono", "size": 13}),
        ] {
            let mut value = profile();
            value["font"] = font;
            let sent: Borders = serde_json::from_value(value).unwrap();
            assert!(loc.borders(Some(sent)).is_err());
            assert!(!loc.state.join("borders.json").exists());
        }
        let _ = std::fs::remove_dir_all(loc.state);
    }
}
