//! The app was called Requiem: what it kept under that name moves to Tempo's
//! folders the first time Tempo runs.

use std::path::Path;

/// Settings, sounds and voice samples, and the web page engine (Linux). Not
/// the whole local data folder: on Windows that's where Requiem is installed.
pub fn from_requiem() {
    if let Some(config) = dirs::config_dir() {
        let (old, new) = (config.join("requiem"), config.join("tempo"));
        if moved(&old, &new) {
            repoint(&new.join("settings.json"), &old.join("sounds"), &new.join("sounds"));
        }
    }
    if let Some(data) = dirs::data_local_dir() {
        for kept in ["voice-samples", "web-engine"] {
            moved(&data.join("requiem").join(kept), &data.join("tempo").join(kept));
        }
    }
}

/// Renames `old` to `new`, unless there's nothing there or `new` is taken.
pub fn moved(old: &Path, new: &Path) -> bool {
    if !old.exists() || new.exists() {
        return false;
    }
    let done = new.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::rename(old, new));
    match &done {
        Ok(()) => log::info!("moved {} to {}", old.display(), new.display()),
        Err(e) => log::warn!("couldn't move {} to {}: {e}", old.display(), new.display()),
    }
    done.is_ok()
}

/// The settings keep the custom sounds by their whole path.
fn repoint(settings: &Path, old: &Path, new: &Path) {
    // As the JSON writes them, without the quotes.
    let written = |p: &Path| serde_json::to_string(&p.to_string_lossy()).ok().map(|s| s[1..s.len() - 1].to_owned());
    let (Ok(text), Some(old), Some(new)) = (std::fs::read_to_string(settings), written(old), written(new)) else { return };
    if text.contains(&old)
        && let Err(e) = std::fs::write(settings, text.replace(&old, &new))
    {
        log::warn!("couldn't point the settings at the moved sounds: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_and_repoints() {
        let root = std::env::temp_dir().join(format!("tempo-migrate-test-{}", std::process::id()));
        let (old, new) = (root.join("requiem"), root.join("tempo"));
        std::fs::create_dir_all(old.join("sounds")).unwrap();
        let sound = |dir: &Path| serde_json::json!({ "file": dir.join("sounds").join("a.wav") }).to_string();
        std::fs::write(old.join("settings.json"), sound(&old)).unwrap();
        assert!(moved(&old, &new));
        repoint(&new.join("settings.json"), &old.join("sounds"), &new.join("sounds"));
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), sound(&new));
        assert!(!moved(&old, &new));
        std::fs::remove_dir_all(root).unwrap();
    }
}
