use std::path::{Path, PathBuf};
use std::process::Command;

use crate::state::AppState;

/// Build a command that does not pop up a console window.
pub fn command(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Locate ffmpeg / ffprobe. Order: configured folder, next to the exe,
/// bundled resources, the dev `binaries/` folder, then PATH.
pub fn find(st: &AppState, name: &str) -> Option<PathBuf> {
    let exe = format!("{name}.exe");
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = st.setting("ffmpeg_dir").filter(|s| !s.trim().is_empty()) {
        dirs.push(PathBuf::from(d));
    }
    if let Some(d) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(d.join("binaries"));
        dirs.push(d);
    }
    if let Some(r) = &st.resource_dir {
        dirs.push(r.clone());
        dirs.push(r.join("binaries"));
    }
    #[cfg(debug_assertions)]
    dirs.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries"));
    if let Some(paths) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&paths));
    }
    dirs.into_iter().map(|d| d.join(&exe)).find(|p| p.is_file())
}
