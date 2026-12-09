use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::Duration;
use sysinfo::{ProcessesToUpdate, System};

#[derive(Clone, Debug)]
pub struct Lockfile {
    pub port: u16,
    pub token: String,
}

#[derive(Clone)]
pub struct Lcu {
    pub lock: Option<Lockfile>,
    pub last_discovery: Option<std::time::Instant>,
    pub client: reqwest::Client,
    pub summoner: Option<Value>,
    pub phase: String,
    pub champion_id: i64,
    pub queue_id: i64,
    pub map_id: String,
    pub client_locale: String,
    pub position: String,
    pub solo_rank: String,
    pub running: bool,
    pub last_ready_check: String,
}

impl Lcu {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .danger_accept_invalid_certs(true)
            .timeout(Duration::from_secs(8))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            lock: None,
            last_discovery: None,
            client,
            summoner: None,
            phase: "None".into(),
            champion_id: 0,
            queue_id: 0,
            map_id: String::new(),
            client_locale: "en_US".into(),
            position: String::new(),
            solo_rank: String::new(),
            running: false,
            last_ready_check: String::new(),
        }
    }

    pub fn ensure_lock(&mut self) -> bool {
        if self.lock.is_none() {
            let now = std::time::Instant::now();
            if let Some(last) = self.last_discovery {
                if now.duration_since(last) < Duration::from_secs(5) {
                    return false;
                }
            }
            self.last_discovery = Some(now);
            self.lock = discover_lockfile();
        }
        self.lock.is_some()
    }

    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<String, String> {
        let lock = self
            .lock
            .clone()
            .ok_or_else(|| "League client is not running".to_string())?;
        let url = format!("https://127.0.0.1:{}{}", lock.port, path);
        let m = reqwest::Method::from_bytes(method.to_uppercase().as_bytes())
            .map_err(|e| format!("bad method: {}", e))?;
        let mut req = self
            .client
            .request(m, &url)
            .basic_auth("riot", Some(lock.token.clone()))
            .header("Accept", "application/json");
        if let Some(value) = body {
            if let Some(text) = value.as_str() {
                req = req
                    .header("Content-Type", "application/json")
                    .body(text.to_string());
            } else {
                req = req.json(value);
            }
        }
        let res = req.send().await.map_err(|e| e.to_string())?;
        let status = res.status();
        let text = res.text().await.map_err(|e| e.to_string())?;
        if status.is_success() {
            Ok(text)
        } else {
            Err(format!("LCU {} {}: {}", status.as_u16(), path, text))
        }
    }

    pub async fn get_json(&self, path: &str) -> Result<Value, String> {
        let text = self.request("GET", path, None).await?;
        serde_json::from_str(&text).map_err(|e| format!("bad LCU json: {}", e))
    }

    pub async fn call(&self, spec: &Value) -> Result<String, String> {
        let method = spec.get("method").and_then(|v| v.as_str()).unwrap_or("GET");
        let url = spec
            .get("url")
            .or_else(|| spec.get("path"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "call-lcu needs a url".to_string())?;
        let body = spec.get("body").filter(|v| !v.is_null());
        self.request(method, url, body).await
    }

    pub async fn refresh(&mut self) -> bool {
        if !self.ensure_lock() {
            if self.running {
                self.running = false;
                self.summoner = None;
            }
            return false;
        }

        match self.get_json("/lol-summoner/v1/current-summoner").await {
            Ok(summoner) if !summoner.is_null() => {
                self.summoner = Some(summoner);
                self.running = true;
            }
            _ => {
                self.lock = None;
                self.running = false;
                self.summoner = None;
                return false;
            }
        }

        if let Ok(phase) = self.get_json("/lol-gameflow/v1/gameflow-phase").await {
            if let Some(text) = phase.as_str() {
                self.phase = text.to_string();
            }
        }

        if let Ok(locale) = self.get_json("/riotclient/region-locale").await {
            if let Some(text) = locale.get("locale").and_then(|value| value.as_str()) {
                self.client_locale = text.to_string();
            }
        }

        if let Ok(session) = self.get_json("/lol-gameflow/v1/session").await {
            if let Some(queue) = session.pointer("/gameData/queue") {
                if let Some(id) = queue.get("id").and_then(|v| v.as_i64()) {
                    self.queue_id = id;
                }
                if let Some(map) = queue.get("mapId") {
                    self.map_id = map
                        .as_str()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| map.to_string());
                }
            }
            if self.map_id.is_empty() {
                if let Some(map) = session.get("map") {
                    if let Some(id) = map.get("id").and_then(|v| v.as_i64()) {
                        self.map_id = id.to_string();
                    }
                }
            }
            if let (Some(selections), Some(puuid)) = (
                session
                    .pointer("/gameData/playerChampionSelections")
                    .and_then(|v| v.as_array()),
                self.summoner
                    .as_ref()
                    .and_then(|s| s.get("puuid"))
                    .and_then(|v| v.as_str()),
            ) {
                if let Some(selection) = selections
                    .iter()
                    .find(|s| s.get("puuid").and_then(|v| v.as_str()) == Some(puuid))
                {
                    if let Some(id) = selection.get("championId").and_then(|v| v.as_i64()) {
                        if id > 0 {
                            self.champion_id = id;
                        }
                    }
                }
            }
        }

        if let Ok(session) = self.get_json("/lol-champ-select/v1/session").await {
            if let Some(id) = session.get("localPlayerCellId").and_then(|v| v.as_i64()) {
                if let Some(team) = session.get("myTeam").and_then(|v| v.as_array()) {
                    if let Some(me) = team
                        .iter()
                        .find(|p| p.get("cellId").and_then(|v| v.as_i64()) == Some(id))
                    {
                        let champ = me.get("championId").and_then(|v| v.as_i64()).unwrap_or(0);
                        let intent = me
                            .get("championPickIntent")
                            .and_then(|v| v.as_i64())
                            .unwrap_or(0);
                        self.champion_id = if champ != 0 { champ } else { intent };
                        if let Some(pos) = me.get("assignedPosition").and_then(|v| v.as_str()) {
                            if !pos.is_empty() {
                                self.position = pos.to_string();
                            }
                        }
                    }
                }
            }
            if let Some(id) = session.get("queueId").and_then(|v| v.as_i64()) {
                self.queue_id = id;
            }
        }

        if let Ok(ready) = self.get_json("/lol-matchmaking/v1/ready-check").await {
            self.last_ready_check = ready
                .get("state")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
        } else {
            self.last_ready_check.clear();
        }

        true
    }

    pub async fn apply_perk_pages(&self, pages: &Value) -> Result<Value, String> {
        let list = pages.as_array().cloned().unwrap_or_default();
        let mut created = Vec::new();
        for page in list {
            let primary = page
                .get("primaryStyleId")
                .or_else(|| page.get("primary_page_id"))
                .cloned()
                .unwrap_or(json!(0));
            let secondary = page
                .get("subStyleId")
                .or_else(|| page.get("secondary_page_id"))
                .cloned()
                .unwrap_or(json!(0));
            let perks = page
                .get("selectedPerkIds")
                .cloned()
                .unwrap_or_else(|| json!([]));
            let body = json!({
                "name": page.get("name").and_then(|v| v.as_str()).unwrap_or("OP.GG Runes"),
                "primaryStyleId": primary,
                "subStyleId": secondary,
                "selectedPerkIds": perks,
                "current": true
            });
            let text = self
                .request("POST", "/lol-perks/v1/pages", Some(&body))
                .await?;
            created.push(serde_json::from_str::<Value>(&text).unwrap_or(Value::Null));
        }
        Ok(Value::Array(created))
    }

    pub async fn apply_spells(&self, spell1: i64, spell2: i64) -> Result<Value, String> {
        let body = json!({ "spell1Id": spell1, "spell2Id": spell2 });
        self.request(
            "PATCH",
            "/lol-champ-select/v1/session/my-selection",
            Some(&body),
        )
        .await
        .map(|_| json!(true))
    }

    pub async fn accept_ready_check(&self) -> Result<Value, String> {
        self.request("POST", "/lol-matchmaking/v1/ready-check/accept", None)
            .await
            .map(|_| json!(true))
    }
}

fn read_lockfile(path: &Path) -> Option<Lockfile> {
    let text = std::fs::read_to_string(path).ok()?;
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() < 5 {
        return None;
    }
    let port = parts[2].parse::<u16>().ok()?;
    Some(Lockfile {
        port,
        token: parts[3].to_string(),
    })
}

fn collect_strings(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(text) => out.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                collect_strings(item, out);
            }
        }
        Value::Object(map) => {
            for item in map.values() {
                collect_strings(item, out);
            }
        }
        _ => {}
    }
}

fn candidate_lockfiles() -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(local) = dirs::data_local_dir() {
        let riot = local.join("Riot Games").join("RiotClientInstalls.json");
        if let Ok(text) = std::fs::read_to_string(&riot) {
            if let Ok(json) = serde_json::from_str::<Value>(&text) {
                let mut strings = Vec::new();
                collect_strings(&json, &mut strings);
                for text in strings {
                    let path = PathBuf::from(&text);
                    if text.to_lowercase().contains("leagueclientux.exe")
                        || text.to_lowercase().contains("league of legends")
                    {
                        let dir = if path.is_dir() {
                            path
                        } else {
                            path.parent().map(|p| p.to_path_buf()).unwrap_or_default()
                        };
                        candidates.push(dir.join("lockfile"));
                    }
                }
            }
        }
    }

    let mut roots = Vec::new();
    for drive in ["C", "D", "E"] {
        roots.push(PathBuf::from(format!(
            "{}:\\Riot Games\\League of Legends",
            drive
        )));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        roots.push(
            PathBuf::from(pf)
                .join("Riot Games")
                .join("League of Legends"),
        );
    }
    if let Some(pf) = std::env::var_os("ProgramFiles(x86)") {
        roots.push(
            PathBuf::from(pf)
                .join("Riot Games")
                .join("League of Legends"),
        );
    }
    if let Some(local) = dirs::data_local_dir() {
        roots.push(local.join("Riot Games").join("League of Legends"));
    }
    for root in roots {
        candidates.push(root.join("lockfile"));
    }
    candidates
}

pub fn discover_lockfile() -> Option<Lockfile> {
    /* Test/CI override: point the client at a mock LCU without touching the
    user's League installation. */
    if let Ok(path) = std::env::var("OPEN_OPGG_LCU_LOCKFILE") {
        if let Some(lock) = read_lockfile(Path::new(&path)) {
            return Some(lock);
        }
    }
    let mut sys = System::new();
    sys.refresh_processes(ProcessesToUpdate::All, true);
    for process in sys.processes().values() {
        let name = process.name().to_string_lossy().to_lowercase();
        if name != "leagueclientux.exe" && name != "leagueclient.exe" {
            continue;
        }
        let mut port = None;
        let mut token = None;
        for arg in process.cmd() {
            let text = arg.to_string_lossy();
            if let Some(value) = text.strip_prefix("--app-port=") {
                port = value.parse::<u16>().ok();
            }
            if let Some(value) = text.strip_prefix("--remoting-auth-token=") {
                token = Some(value.to_string());
            }
        }
        if let (Some(port), Some(token)) = (port, token) {
            return Some(Lockfile { port, token });
        }
        if let Some(exe) = process.exe() {
            if let Some(lock) = read_lockfile(&exe.with_file_name("lockfile")) {
                return Some(lock);
            }
        }
    }

    for path in candidate_lockfiles() {
        if let Some(lock) = read_lockfile(&path) {
            return Some(lock);
        }
    }
    None
}
