//! Agent access: on or off, the access key, and the hosts agents may test without asking.
use crate::store::JsonStore;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

const NAME: &str = "settings";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Host {
    pub origin: String,
    pub since: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    agents: bool,
    key: String,
    hosts: Vec<Host>,
}

pub struct Settings {
    store: JsonStore,
    now: Mutex<Saved>,
}

fn random_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("Could not make an access key: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Settings {
    /// A missing or damaged file means agent access is off.
    pub fn open(dir: &Path) -> Self {
        let store = JsonStore::new(dir.to_path_buf());
        let saved = store.get(NAME).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default();
        Settings { store, now: Mutex::new(saved) }
    }

    fn now(&self) -> MutexGuard<'_, Saved> {
        self.now.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn change(&self, work: impl FnOnce(&mut Saved)) -> Result<(), String> {
        let mut now = self.now();
        let mut next = now.clone();
        work(&mut next);
        self.store.save(NAME, &next)?;
        *now = next;
        Ok(())
    }

    pub fn enabled(&self) -> bool {
        let now = self.now();
        now.agents && now.key.len() == 64
    }

    pub fn key(&self) -> String {
        self.now().key.clone()
    }

    pub fn enable(&self, on: bool) -> Result<(), String> {
        let key = if on && self.key().len() != 64 { Some(random_key()?) } else { None };
        self.change(|s| {
            s.agents = on;
            if let Some(key) = key {
                s.key = key;
            }
        })
    }

    pub fn new_key(&self) -> Result<(), String> {
        let key = random_key()?;
        self.change(|s| s.key = key)
    }

    pub fn hosts(&self) -> Vec<Host> {
        self.now().hosts.clone()
    }

    pub fn allows(&self, origin: &str) -> bool {
        self.now().hosts.iter().any(|h| h.origin == origin)
    }

    pub fn allow(&self, origins: &[String], since: &str) -> Result<(), String> {
        self.change(|s| {
            for origin in origins {
                if !s.hosts.iter().any(|h| h.origin == *origin) {
                    s.hosts.push(Host { origin: origin.clone(), since: since.into() });
                }
            }
        })
    }

    pub fn forget(&self, origin: &str) -> Result<(), String> {
        self.change(|s| s.hosts.retain(|h| h.origin != origin))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_restart_and_a_damaged_file() {
        let dir = std::env::temp_dir().join(format!("octo-{}", uuid::Uuid::new_v4()));
        let first = Settings::open(&dir);
        assert!(!first.enabled(), "off until switched on");
        first.enable(true).unwrap();
        first.allow(&["https://a.example".into()], "2026-12-25").unwrap();
        let again = Settings::open(&dir);
        assert!(again.enabled() && again.key() == first.key() && again.allows("https://a.example"));
        assert!(!again.allows("http://a.example") && !again.allows("https://a.example:8443"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join("settings.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::write(dir.join("settings.json"), r#"{"agents":true"#).unwrap();
        let damaged = Settings::open(&dir);
        assert!(!damaged.enabled() && !damaged.allows("https://a.example"));
        std::fs::write(dir.join("settings.json"), r#"{"agents":true,"key":""}"#).unwrap();
        assert!(!Settings::open(&dir).enabled(), "never open without a key");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
