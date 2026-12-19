use std::{env, path::PathBuf};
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
