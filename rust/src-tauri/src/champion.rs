use serde_json::{json, Value};

const CHAMPION_API: &str = "https://lol-api-champion.op.gg";
const DESKTOP_DATA: &str = "https://desktop-app-data.op.gg";

#[derive(Debug, Clone)]
pub struct ChampionQuery {
    pub lane: String,
    pub champion_id: i64,
    pub queue_id: i64,
    pub is_live: bool,
    pub region: String,
    pub tier: String,
    pub target_champion: i64,
    pub version: String,
    pub role: String,
}

impl ChampionQuery {
    pub fn from_args(args: &[Value]) -> Self {
        let flat = if let Some(inner) = args.first().and_then(|v| v.as_array()) {
            inner.clone()
        } else {
            args.to_vec()
        };
        let text = |index: usize, fallback: &str| {
            flat.get(index)
                .and_then(|v| v.as_str())
                .unwrap_or(fallback)
                .to_string()
        };
        let number = |index: usize, fallback: i64| {
            flat.get(index).and_then(|v| v.as_i64()).unwrap_or(fallback)
        };
        Self {
            lane: text(0, ""),
            champion_id: number(1, 0),
            queue_id: number(2, 420),
            is_live: flat.get(3).and_then(|v| v.as_bool()).unwrap_or(false),
            region: text(4, "GLOBAL"),
            tier: text(5, "emerald_plus"),
            target_champion: number(6, -1),
            version: text(7, ""),
            role: text(8, ""),
        }
    }
}

pub fn mode_for(queue_id: i64, map_id: &str) -> &'static str {
    let map = map_id.to_uppercase();
    if map == "KIWI_JADE" || queue_id == 2450 {
        "aram_mayhem_classic"
    } else if map == "JADE" || queue_id == 4300 || queue_id == 4310 {
        "classic"
    } else if map == "URF" || map == "ARURF" || queue_id == 900 || queue_id == 1900 {
        "urf"
    } else if map == "ARAM"
        || map == "KIWI"
        || [450, 720, 2400, 2401, 2403, 2405, 3240].contains(&queue_id)
    {
        "aram"
    } else if map == "CHERRY" || [1700, 1710, 1750].contains(&queue_id) {
        "arena"
    } else {
        "ranked"
    }
}

fn region_of(query: &ChampionQuery) -> String {
    let region = query.region.trim();
    if region.is_empty() {
        "GLOBAL".to_string()
    } else {
        region.to_uppercase()
    }
}

fn tier_of(query: &ChampionQuery, mode: &str) -> String {
    let tier = query.tier.trim();
    if !tier.is_empty() {
        return tier.to_string();
    }
    match mode {
        "aram" | "urf" => "emerald_plus".to_string(),
        _ => String::new(),
    }
}

async fn get_json(http: &reqwest::Client, url: &str) -> Result<Value, String> {
    let res = http
        .get(url)
        .header("User-Agent", "OP.GG Desktop App")
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(format!("{} {}: {}", status.as_u16(), url, text));
    }
    serde_json::from_str(&text).map_err(|e| format!("bad json from {}: {}", url, e))
}

async fn summaries(
    http: &reqwest::Client,
    region: &str,
    mode: &str,
    champion_id: i64,
    tier: &str,
    version: &str,
) -> Option<Value> {
    let url = format!(
        "{}/api/{}/champions/{}/{}/summaries?tier={}&version={}",
        CHAMPION_API, region, mode, champion_id, tier, version
    );
    let body = get_json(http, &url).await.ok()?;
    body.get("data").cloned()
}

pub async fn fetch(
    http: &reqwest::Client,
    query: &ChampionQuery,
    map_id: &str,
) -> Result<Value, String> {
    if query.champion_id <= 0 {
        return Err("champion id is required".to_string());
    }

    let region = region_of(query);
    let mode = mode_for(query.queue_id, map_id);
    let mut lane = query.lane.trim().to_lowercase();
    let tier = tier_of(query, mode);
    let is_ranked = mode == "ranked" || mode == "classic";

    let mut summary = Value::Null;
    if is_ranked && (lane.is_empty() || mode == "classic") {
        if let Some(body) = summaries(
            http,
            &region,
            mode,
            query.champion_id,
            &tier,
            &query.version,
        )
        .await
        {
            summary = body.clone();
            if let Some(positions) = body.get("positions").and_then(|v| v.as_array()) {
                if lane.is_empty() || mode == "classic" {
                    let found = positions.iter().any(|p| {
                        p.get("name")
                            .and_then(|v| v.as_str())
                            .map(|name| name.to_lowercase() == lane)
                            .unwrap_or(false)
                    });
                    if !found {
                        if let Some(name) = positions
                            .first()
                            .and_then(|p| p.get("name"))
                            .and_then(|v| v.as_str())
                        {
                            lane = name.to_lowercase();
                        }
                    }
                }
            }
        }
    }
    if lane.is_empty() {
        lane = "top".to_string();
    }

    let base = format!(
        "{}/api/{}/champions/{}/{}",
        CHAMPION_API, region, mode, query.champion_id
    );
    let url = if is_ranked {
        let target = if query.target_champion < 0 {
            String::new()
        } else {
            query.target_champion.to_string()
        };
        let mut url = format!(
            "{}/{}?tier={}&target_champion={}&version={}&role={}&is_more=true",
            base, lane, tier, target, query.version, query.role
        );
        if mode == "classic" {
            url.push_str("&hl=en_US");
        }
        url
    } else if mode == "arena" {
        format!("{}/?tier={}&version={}", base, tier, query.version)
    } else if mode == "aram_mayhem_classic" {
        format!(
            "{}/none?tier={}&version={}&is_more=true",
            base, tier, query.version
        )
    } else {
        format!("{}/none?tier={}&version={}", base, tier, query.version)
    };

    let detail_body = get_json(http, &url).await?;
    let detail = detail_body.get("data").cloned().unwrap_or(Value::Null);
    if detail.is_null() {
        return Err("empty champion response".to_string());
    }

    let tips_url = format!("{}/tips/en/tips_{}.json", DESKTOP_DATA, query.champion_id);
    let tips = get_json(http, &tips_url)
        .await
        .ok()
        .and_then(|body| body.get("data").cloned())
        .unwrap_or(Value::Null);

    let live_op = Value::Null;

    Ok(json!({
        "queueId": query.queue_id,
        "lane": lane,
        "data": detail,
        "tips": tips,
        "liveOP": live_op,
        "summary": summary,
    }))
}

fn flatten_builds(data: &Value) -> Vec<(Value, Value)> {
    let mut out = Vec::new();
    let pages = data
        .get("rune_pages")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for page in pages {
        let builds = page
            .get("builds")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        for build in builds {
            out.push((page.clone(), build));
        }
    }
    out
}

pub fn perk_page(data: &Value, index: usize) -> Option<Value> {
    let builds = flatten_builds(data);
    let (page, build) = builds.get(index)?;
    let mut ids: Vec<Value> = Vec::new();
    for key in ["primary_rune_ids", "secondary_rune_ids", "stat_mod_ids"] {
        if let Some(items) = build.get(key).and_then(|v| v.as_array()) {
            ids.extend(items.iter().cloned());
        }
    }
    let primary = build
        .get("primary_page_id")
        .or_else(|| page.get("primary_page_id"))
        .cloned()
        .unwrap_or(json!(0));
    let secondary = build
        .get("secondary_page_id")
        .or_else(|| page.get("secondary_page_id"))
        .cloned()
        .unwrap_or(json!(0));
    Some(json!({
        "id": build.get("id").cloned().unwrap_or(json!(0)),
        "name": format!("OP.GG Runes {}", index + 1),
        "primaryStyleId": primary,
        "subStyleId": secondary,
        "selectedPerkIds": ids,
        "play": build.get("play").cloned().unwrap_or(json!(0)),
        "win": build.get("win").cloned().unwrap_or(json!(0)),
        "pickRate": build.get("pick_rate").cloned().unwrap_or(json!(0)),
    }))
}

pub fn best_rune_page(data: &Value) -> Option<Value> {
    perk_page(data, 0)
}

pub fn best_spells(data: &Value) -> Option<(i64, i64)> {
    let list = data.get("summoner_spells")?.as_array()?;
    let first = list.first()?;
    let ids = first.get("ids")?.as_array()?;
    if ids.len() < 2 {
        return None;
    }
    Some((ids[0].as_i64()?, ids[1].as_i64()?))
}

pub fn item_set(data: &Value, champion_name: &str) -> Value {
    let mut blocks = Vec::new();
    let groups = [
        ("Starter", "starter_items"),
        ("Boots", "boots"),
        ("Core", "core_items"),
        ("Situational", "last_items"),
    ];
    for (label, key) in groups {
        let items = data
            .get(key)
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        if items.is_empty() {
            continue;
        }
        let first = items.first().cloned().unwrap_or(Value::Null);
        let ids = first
            .get("ids")
            .cloned()
            .or_else(|| first.get("id").map(|v| json!([v])))
            .unwrap_or_else(|| json!([]));
        let entries: Vec<Value> = ids
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|id| json!({ "id": id.to_string(), "count": 1 }))
            .collect();
        blocks.push(json!({ "type": label, "items": entries }));
    }
    json!({
        "title": format!("OP.GG {}", champion_name),
        "type": "custom",
        "map": "any",
        "mode": "any",
        "priority": true,
        "sortrank": 0,
        "startedFrom": "opgg-rust",
        "blocks": blocks,
    })
}
