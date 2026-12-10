use serde_json::{Map, Value};
use std::fs;
use std::path::PathBuf;

/// A small atomic JSON store that mirrors the electron-store surface the
/// renderer uses: storeGet, storeSet, storeRemove.
pub struct Store {
    path: PathBuf,
    data: Map<String, Value>,
}

impl Store {
    pub fn load() -> Self {
        let dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("open-opgg");
        let path = dir.join("settings.json");
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let mut store = Self { path, data };
        store.apply_defaults();
        store
    }

    fn apply_defaults(&mut self) {
        let defaults: [(&str, Value); 9] = [
            ("i18n", Value::String("en".into())),
            ("onboardingSelected", Value::Bool(false)),
            ("owConsent", Value::String("read".into())),
            ("gameDataConsent", Value::Bool(true)),
            ("lol.autoSettings.autorune", Value::Bool(false)),
            ("lol.autoSettings.autoitem", Value::Bool(false)),
            ("lol.autoSettings.isSpell", Value::Bool(false)),
            ("lol.autoSettings.autoaccept", Value::Bool(false)),
            ("lol.autoSettings.spellLocation", Value::String("f".into())),
        ];
        for (key, value) in defaults {
            self.data.entry(key.to_string()).or_insert(value);
        }
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.data.get(key).cloned()
    }

    pub fn get_str(&self, key: &str) -> Option<String> {
        self.get(key)
            .and_then(|v| v.as_str().map(|s| s.to_string()))
    }

    pub fn get_bool(&self, key: &str) -> bool {
        self.get(key).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    pub fn set(&mut self, key: String, value: Value) {
        self.data.insert(key, value);
        self.save();
    }

    pub fn remove(&mut self, key: &str) {
        self.data.remove(key);
        self.save();
    }

    /// Drop every key beginning with `prefix` in one save. Used to purge the
    /// multi-megabyte dead fileCache.* blobs from settings.json.
    pub fn remove_prefix(&mut self, prefix: &str) {
        let keys: Vec<String> = self
            .data
            .keys()
            .filter(|key| key.starts_with(prefix))
            .cloned()
            .collect();
        if keys.is_empty() {
            return;
        }
        for key in keys {
            self.data.remove(&key);
        }
        self.save();
    }

    pub fn clear(&mut self) {
        self.data.clear();
        self.apply_defaults();
        self.save();
    }

    pub fn all(&self) -> Value {
        Value::Object(self.data.clone())
    }

    fn save(&self) {
        let Some(parent) = self.path.parent() else {
            return;
        };
        let _ = fs::create_dir_all(parent);
        let tmp = self.path.with_extension("json.tmp");
        let payload =
            serde_json::to_vec_pretty(&Value::Object(self.data.clone())).unwrap_or_default();
        if fs::write(&tmp, payload).is_ok() {
            let _ = fs::rename(&tmp, &self.path);
        }
    }
}
