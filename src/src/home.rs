//! Where saved data lives: `OctoPancake` in the system's app data folder, such as `~/Library/Application Support`.
use std::fs;
use std::path::{Path, PathBuf};

/// Everything the app saves.
const ITEMS: [&str; 4] = ["plans", "runs", "run-summaries", "settings.json"];

/// Makes the folder and brings over what earlier versions kept, from the first of `olds` that holds any.
/// Returns the folder to use: the old one when that move fails, so nobody opens the app to find their plans gone.
pub fn prepare(home: &Path, olds: &[&Path]) -> PathBuf {
    let old = if holds_data(home) { None } else { olds.iter().find(|old| holds_data(old)) };
    let result = make_private(home).and_then(|()| old.map_or(Ok(()), |old| bring_over(home, old)));
    match (result, old) {
        (Ok(()), _) => home.to_path_buf(),
        (Err(error), Some(old)) => {
            eprintln!("Could not move saved data to {}: {error}", home.display());
            old.to_path_buf()
        }
        (Err(error), None) => {
            eprintln!("Could not create {}: {error}", home.display());
            home.to_path_buf() // saving will report it in the window
        }
    }
}

fn holds_data(folder: &Path) -> bool {
    ITEMS.iter().any(|item| folder.join(item).exists())
}

fn make_private(home: &Path) -> std::io::Result<()> {
    if home.is_dir() {
        return Ok(());
    }
    let mut folder = fs::DirBuilder::new();
    folder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.create(home)
}

/// Moves all of it or nothing.
fn bring_over(home: &Path, old: &Path) -> std::io::Result<()> {
    let mut moved = Vec::new();
    for item in ITEMS.iter().filter(|item| old.join(item).exists()) {
        if let Err(error) = fs::rename(old.join(item), home.join(item)) {
            for back in moved {
                fs::rename(home.join(back), old.join(back))?;
            }
            return Err(error);
        }
        moved.push(item);
    }
    let _ = fs::remove_dir(old); // only works when it is empty
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders() -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("octo-{}", uuid::Uuid::new_v4()));
        let (home, old) = (root.join("home/OctoPancake"), root.join("old"));
        fs::create_dir_all(root.join("home")).unwrap();
        fs::create_dir_all(old.join("plans")).unwrap();
        fs::create_dir_all(old.join("runs")).unwrap();
        fs::write(old.join("plans/a.json"), "old").unwrap();
        fs::write(old.join("settings.json"), "s").unwrap();
        fs::write(old.join("other-program.db"), "x").unwrap();
        (root, home, old)
    }

    #[test]
    fn a_new_user_gets_a_private_empty_folder() {
        let (root, home, _) = folders();
        assert_eq!(prepare(&home, &[&root.join("never-existed")]), home);
        assert_eq!(fs::read_dir(&home).unwrap().count(), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn earlier_data_moves_once_and_nothing_is_overwritten() {
        let (root, home, old) = folders();
        assert_eq!(prepare(&home, &[&old]), home);
        assert_eq!(fs::read_to_string(home.join("plans/a.json")).unwrap(), "old");
        assert!(home.join("settings.json").exists() && !old.join("plans").exists());
        assert!(old.join("other-program.db").exists(), "only the app's own files move");
        fs::create_dir_all(old.join("plans")).unwrap(); // an older version was opened again
        fs::write(old.join("plans/a.json"), "older").unwrap();
        prepare(&home, &[&old]);
        assert_eq!(fs::read_to_string(home.join("plans/a.json")).unwrap(), "old");
        assert!(old.join("plans/a.json").exists(), "and nothing is deleted");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_newest_earlier_folder_with_data_is_used() {
        let (root, home, old) = folders();
        let newer = root.join(".newer");
        fs::create_dir_all(newer.join("plans")).unwrap();
        fs::write(newer.join("plans/b.json"), "newer").unwrap();
        prepare(&home, &[&newer, &old]);
        assert!(home.join("plans/b.json").exists() && !home.join("plans/a.json").exists(), "never a mix of two");
        assert!(old.join("plans/a.json").exists() && !newer.exists(), "an emptied folder goes, one with data stays");
        fs::remove_dir_all(&home).unwrap();
        fs::create_dir_all(&newer).unwrap(); // there, but without data
        prepare(&home, &[&newer, &old]);
        assert!(home.join("plans/a.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_move_leaves_everything_where_it_was() {
        use std::os::unix::fs::PermissionsExt;
        let (root, home, old) = folders();
        let mode = |m| fs::set_permissions(old.join("runs"), fs::Permissions::from_mode(m)).unwrap();
        mode(0o500); // macOS and Linux refuse to move a folder they can't write to
        let used = prepare(&home, &[&old]);
        mode(0o700);
        assert_eq!(used, old);
        assert!(old.join("plans/a.json").exists() && old.join("settings.json").exists() && !home.join("plans").exists());
        assert_eq!(prepare(&home, &[&old]), home, "and the next start tries again");
        assert!(home.join("plans/a.json").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
