use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::PathBuf;

/// One JSON file per item, named by its id.
pub struct JsonStore {
    dir: PathBuf,
}

impl JsonStore {
    pub fn new(dir: PathBuf) -> Self {
        JsonStore { dir }
    }

    fn file(&self, id: &str) -> Result<PathBuf, String> {
        let safe = (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        if safe { Ok(self.dir.join(format!("{id}.json"))) } else { Err("Bad id".into()) }
    }

    pub fn get(&self, id: &str) -> Result<Value, String> {
        let text = fs::read(self.file(id)?).map_err(|e| format!("Could not open it: {e}"))?;
        serde_json::from_slice(&text).map_err(|e| format!("The saved file is damaged: {e}"))
    }

    /// Like `get`, but a missing item is not an error.
    pub fn find(&self, id: &str) -> Result<Option<Value>, String> {
        if self.file(id)?.exists() { self.get(id).map(Some) } else { Ok(None) }
    }

    /// Writes to a temporary file first, so a crash can't leave half a file.
    pub fn save(&self, id: &str, item: &impl Serialize) -> Result<(), String> {
        let file = self.file(id)?;
        let temporary = self.dir.join(format!("{id}.{}.tmp", uuid::Uuid::new_v4()));
        let write = || -> std::io::Result<()> {
            fs::create_dir_all(&self.dir)?;
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
            options.open(&temporary)?.write_all(&serde_json::to_vec(item)?)?;
            fs::rename(&temporary, &file)
        };
        write().map_err(|e| format!("Could not save: {e}"))
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        match fs::remove_file(self.file(id)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("Could not delete: {e}")),
            _ => Ok(()),
        }
    }

    pub fn list(&self) -> Result<Vec<Value>, String> {
        let entries = match fs::read_dir(&self.dir) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            other => other.map_err(|e| format!("Could not read saved items: {e}"))?,
        };
        let files = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json"));
        Ok(files
            .filter_map(|path| {
                let item = fs::read(&path).ok().and_then(|text| serde_json::from_slice(&text).ok());
                if item.is_none() {
                    eprintln!("Skipped unreadable file {}", path.display());
                }
                item
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn saves_lists_skips_broken_files_and_refuses_odd_ids() {
        let dir = std::env::temp_dir().join(format!("octo-{}", uuid::Uuid::new_v4()));
        let store = JsonStore::new(dir.clone());
        assert!(store.list().unwrap().is_empty());
        store.save("a", &json!({ "n": 1 })).unwrap();
        store.save("a", &json!({ "n": 2 })).unwrap();
        fs::write(dir.join("bad.json"), "{").unwrap();
        assert_eq!(store.list().unwrap(), vec![json!({ "n": 2 })]);
        assert_eq!(store.get("a").unwrap()["n"], 2);
        assert!(store.get("../a").is_err() && store.save("", &1).is_err());
        store.delete("a").unwrap();
        store.delete("a").unwrap();
        assert!(store.get("a").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
