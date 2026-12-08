//! LCU automation for Open OP.GG: runes, summoner spells, item sets, auto-accept.
//!
//! This module is self-contained and only uses the *existing* public surface of
//! `crate::lcu::Lcu` (`request`, `get_json`, `apply_spells`,
//! `accept_ready_check`, fields `summoner` / `champion_id` / `queue_id`) and
//! `crate::champion` (`best_rune_page`, `best_spells`, `item_set`).
//!
//! # Integration with `poll_lcu` in `main.rs`
//!
//! There is currently **no** `mod auto;` in `main.rs`, no `AutoTracker` field on
//! `AppState`, and no call site in the poll loop. The snippet below is the exact
//! wiring required (three edits); nothing in this file depends on it.
//!
//! ```rust,ignore
//! // ---------------------------------------------------------------- main.rs
//! // (1) top of the file, next to `mod champion; mod lcu; mod store;`
//! mod auto;
//!
//! // (2) AppState: one extra field ...
//! struct AppState {
//!     // ... existing fields unchanged ...
//!     auto: Mutex<auto::AutoTracker>,
//! }
//! // ... and in AppState::new():
//! auto: Mutex::new(auto::AutoTracker::new()),
//!
//! // (3) inside `async fn poll_lcu`, AFTER the block that copies `snapshot`
//! //     into `state.lcu` and AFTER the "__status" emit, REPLACE the existing
//! //     `if snapshot.last_ready_check == "InProgress" { ... }` block with:
//!
//! if snapshot.running {
//!     // Settings are read in a scope so no MutexGuard is alive across an await.
//!     let settings = { auto::AutoSettings::from_store(&state.store.lock().unwrap()) };
//!
//!     // `last_champion` holds the inner `data` object from `get-champion-data`,
//!     // which is exactly what `champion::best_rune_page` / `best_spells` /
//!     // `item_set` expect.
//!     let data = { state.last_champion.lock().unwrap().clone().unwrap_or(Value::Null) };
//!
//!     if snapshot.phase == "ChampSelect" && snapshot.champion_id > 0 {
//!         // `should_fire` marks each action consumed, so every action fires at
//!         // most once per champion lock.
//!         let plan = {
//!             state
//!                 .auto
//!                 .lock()
//!                 .unwrap()
//!                 .should_fire(&settings, snapshot.champion_id, snapshot.queue_id, &data)
//!         };
//!
//!         if plan.runes {
//!             if let Err(error) = auto::apply_runes(&snapshot, &data).await {
//!                 eprintln!("[auto] runes: {}", error);
//!             }
//!         }
//!
//!         if plan.spells {
//!             if let Err(error) = auto::apply_spells_with(&snapshot, &data, &settings).await {
//!                 eprintln!("[auto] spells: {}", error);
//!             }
//!         }
//!
//!         if plan.items {
//!             if let Some(summoner_id) = auto::summoner_id(&snapshot.summoner) {
//!                 let name = auto::champion_name(&snapshot, snapshot.champion_id).await;
//!                 if let Err(error) =
//!                     auto::apply_items(&snapshot, &data, summoner_id, &name).await
//!                 {
//!                     eprintln!("[auto] items: {}", error);
//!                 }
//!             } else {
//!                 eprintln!("[auto] items: current summoner has no summonerId");
//!             }
//!         }
//!     } else {
//!         // Leaving champ select (or dodge) re-arms automation for the next
//!         // lock, otherwise re-picking the same champion would never fire.
//!         state.auto.lock().unwrap().reset();
//!     }
//!
//!     // Auto-accept is independent of champ select; it only acts on
//!     // /lol-matchmaking/v1/ready-check state == "InProgress".
//!     if let Err(error) = auto::maybe_auto_accept(&snapshot, &settings).await {
//!         eprintln!("[auto] accept: {}", error);
//!     }
//! }
//! // ---------------------------------------------------------------------------
//! ```
//!
//! Fields the poll loop must keep in sync for this module to behave:
//!
//! * `AppState.auto` — `should_fire` mutates it (last champion/queue id, last
//!   item hash, last spell pair); call `reset()` when the phase leaves
//!   ChampSelect and on LCU disconnect (`!ok`).
//! * `AppState.last_champion` — populated by `get-champion-data`; automation
//!   reads it and never fetches champion data on its own.
//! * `Lcu.champion_id`, `Lcu.queue_id`, `Lcu.summoner`, `Lcu.phase` — read from
//!   the refreshed snapshot.
//!
//! APIs that would have been nicer but do **not** exist today (see the comments
//! at each use site instead of editing other modules):
//!
//! * `Lcu` has no `summoner_id()` accessor and no `champion_name()` helper, so
//!   `summoner_id()` / `champion_name()` are implemented here on top of
//!   `Lcu::get_json` and the existing `summoner: Option<Value>` field.
//! * `Store` has no `get_auto_settings()`, so `AutoSettings::from_store` is
//!   layered on `Store::get_bool` / `Store::get_str`.
//! * `Lcu::apply_perk_pages` never deletes old pages, hence the explicit
//!   GET/DELETE pass in `apply_runes`.

#![allow(dead_code)]

use serde_json::{json, Value};

use crate::champion;
use crate::lcu::Lcu;
use crate::store::Store;

/// Every item set / rune page this app creates starts with this prefix so it can
/// be found and replaced on the next champion lock.
const OPGG_PREFIX: &str = "OP.GG";

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// Which physical key the *first* recommended summoner spell is bound to.
///
/// LCU maps `spell1Id` to the `D` key and `spell2Id` to the `F` key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellLocation {
    /// First recommended spell goes on `D` (`spell1Id`).
    D,
    /// First recommended spell goes on `F` (`spell2Id`).
    F,
}

impl SpellLocation {
    /// Lenient parse of `lol.autoSettings.spellLocation`: anything starting with
    /// `d` is `D`; everything else falls back to `F` (the store default).
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "d" | "df" => SpellLocation::D,
            _ => SpellLocation::F,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            SpellLocation::D => "d",
            SpellLocation::F => "f",
        }
    }
}

impl Default for SpellLocation {
    fn default() -> Self {
        // Mirrors the default in `store::Store::apply_defaults`.
        SpellLocation::F
    }
}

/// The four automation toggles plus the spell key preference, read from the
/// same flat keys the renderer writes via `lol:set-auto-setting`:
///
/// | field            | store key                        |
/// |------------------|----------------------------------|
/// | `auto_runes`     | `lol.autoSettings.autorune`      |
/// | `auto_items`     | `lol.autoSettings.autoitem`      |
/// | `auto_spells`    | `lol.autoSettings.isSpell`       |
/// | `auto_accept`    | `lol.autoSettings.autoaccept`    |
/// | `spell_location` | `lol.autoSettings.spellLocation` |
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoSettings {
    pub auto_runes: bool,
    pub auto_items: bool,
    pub auto_spells: bool,
    pub auto_accept: bool,
    pub spell_location: SpellLocation,
}

impl Default for AutoSettings {
    fn default() -> Self {
        Self {
            auto_runes: false,
            auto_items: false,
            auto_spells: false,
            auto_accept: false,
            spell_location: SpellLocation::default(),
        }
    }
}

impl AutoSettings {
    /// Read the automation settings out of the on-disk store.
    pub fn from_store(store: &Store) -> Self {
        Self {
            auto_runes: store.get_bool("lol.autoSettings.autorune"),
            auto_items: store.get_bool("lol.autoSettings.autoitem"),
            auto_spells: store.get_bool("lol.autoSettings.isSpell"),
            auto_accept: store.get_bool("lol.autoSettings.autoaccept"),
            spell_location: SpellLocation::parse(
                &store
                    .get_str("lol.autoSettings.spellLocation")
                    .unwrap_or_else(|| "f".to_string()),
            ),
        }
    }

    /// Same as [`AutoSettings::from_store`] but for an already-serialised store
    /// (`Store::all()` / the bootstrap payload). Handles both flat dotted keys
    /// and a nested object, and accepts `"true"`/`1` for booleans.
    pub fn from_value(value: &Value) -> Self {
        Self {
            auto_runes: flag_of(pick_path(value, "lol.autoSettings.autorune")),
            auto_items: flag_of(pick_path(value, "lol.autoSettings.autoitem")),
            auto_spells: flag_of(pick_path(value, "lol.autoSettings.isSpell")),
            auto_accept: flag_of(pick_path(value, "lol.autoSettings.autoaccept")),
            spell_location: pick_path(value, "lol.autoSettings.spellLocation")
                .and_then(|value| value.as_str())
                .map(SpellLocation::parse)
                .unwrap_or_default(),
        }
    }

    /// `true` when at least one champion-select automation (not auto-accept) is
    /// enabled. Useful to skip work entirely when everything is off.
    pub fn any_champion_select(&self) -> bool {
        self.auto_runes || self.auto_items || self.auto_spells
    }
}

// ---------------------------------------------------------------------------
// Outcomes / plans
// ---------------------------------------------------------------------------

/// Result of one automation action. Used instead of `()` so the poll loop can
/// log something meaningful without knowing the LCU payload shapes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoOutcome {
    /// Stable action name: `"runes"`, `"spells"`, `"items"`, `"auto-accept"`.
    pub action: &'static str,
    /// `true` when the LCU was actually mutated, `false` for a no-op.
    pub changed: bool,
    /// Human readable detail, safe to log (never contains a token).
    pub detail: String,
}

impl AutoOutcome {
    pub fn done(action: &'static str, detail: impl Into<String>) -> Self {
        Self {
            action,
            changed: true,
            detail: detail.into(),
        }
    }

    pub fn skipped(action: &'static str, detail: impl Into<String>) -> Self {
        Self {
            action,
            changed: false,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for AutoOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} ({})",
            self.action,
            if self.changed { "applied" } else { "skipped" },
            self.detail
        )
    }
}

/// Which actions the poll loop should run for the current tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutoPlan {
    pub runes: bool,
    pub spells: bool,
    pub items: bool,
}

impl AutoPlan {
    pub fn any(self) -> bool {
        self.runes || self.spells || self.items
    }
}

// ---------------------------------------------------------------------------
// Tracker: fire exactly once per champion lock
// ---------------------------------------------------------------------------

/// Remembers what was already pushed to the LCU so the 1 Hz poll loop performs
/// each action at most once per champion lock.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AutoTracker {
    /// Champion of the lock the actions were fired for (`0` = none yet).
    pub last_champion_id: i64,
    /// Queue of that lock, so switching queues re-arms automation.
    pub last_queue_id: i64,
    /// FNV-1a hash of the last pushed item set (`0` = nothing pushed).
    pub last_item_hash: u64,
    /// Last pushed `(spell1Id, spell2Id)` pair (`None` = nothing pushed).
    pub last_spell_pair: Option<(i64, i64)>,
    /// Runes were already pushed for `last_champion_id`.
    runes_fired: bool,
}

impl AutoTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forget everything. Call when the phase leaves `ChampSelect`, on dodge,
    /// or when the LCU disconnects.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Re-arm one action whose LCU call failed, without re-firing the others.
    pub fn retry(&mut self, plan: AutoPlan) {
        if plan.runes {
            self.runes_fired = false;
        }
        if plan.spells {
            self.last_spell_pair = None;
        }
        if plan.items {
            self.last_item_hash = 0;
        }
    }

    /// Decide what to fire now and mark it consumed.
    ///
    /// Call with the refreshed values of `Lcu.champion_id` / `Lcu.queue_id` and
    /// the champion data from `last_champion`. Passing `champion_id <= 0`
    /// resets the tracker (acts as "champ select ended").
    ///
    /// Marking is optimistic: if the subsequent LCU call fails, call
    /// [`AutoTracker::retry`] with the returned plan on the next tick.
    pub fn should_fire(
        &mut self,
        settings: &AutoSettings,
        champion_id: i64,
        queue_id: i64,
        data: &Value,
    ) -> AutoPlan {
        let mut plan = AutoPlan::default();

        if champion_id <= 0 {
            self.reset();
            return plan;
        }
        if !data.is_object() {
            return plan;
        }

        if champion_id != self.last_champion_id || queue_id != self.last_queue_id {
            // New lock: everything becomes eligible again.
            self.last_champion_id = champion_id;
            self.last_queue_id = queue_id;
            self.runes_fired = false;
            self.last_spell_pair = None;
            self.last_item_hash = 0;
        }

        if settings.auto_runes && !self.runes_fired && champion::best_rune_page(data).is_some() {
            plan.runes = true;
            self.runes_fired = true;
        }

        if settings.auto_spells {
            if let Some(pair) = champion::best_spells(data) {
                if self.last_spell_pair != Some(pair) {
                    plan.spells = true;
                    self.last_spell_pair = Some(pair);
                }
            }
        }

        if settings.auto_items && has_item_blocks(data) {
            // The champion name only affects the set title, so hashing with a
            // placeholder detects "the recommended build changed".
            let hash = hash_value(&champion::item_set(data, "_"));
            if hash != 0 && hash != self.last_item_hash {
                plan.items = true;
                self.last_item_hash = hash;
            }
        }

        plan
    }
}

// ---------------------------------------------------------------------------
// Runes
// ---------------------------------------------------------------------------

/// Replace the user's OP.GG rune page with the best build from `data`.
///
/// Flow, matching the real client:
/// 1. `GET    /lol-perks/v1/pages` — list current pages.
/// 2. `DELETE /lol-perks/v1/pages/{id}` — for every custom page whose name
///    starts with `OP.GG`.
/// 3. `POST   /lol-perks/v1/pages` — create the new page and make it current.
///
/// Riot-owned readonly pages are skipped; individual delete errors are ignored
/// because the LCU refuses to delete the *currently selected* page, and step 3
/// replaces that selection anyway.
pub async fn apply_runes(lcu: &Lcu, data: &Value) -> Result<AutoOutcome, String> {
    let page = champion::best_rune_page(data)
        .ok_or_else(|| "no rune page in champion data".to_string())?;

    let primary = page
        .get("primaryStyleId")
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let secondary = page
        .get("subStyleId")
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let selected_perk_ids: Vec<i64> = page
        .get("selectedPerkIds")
        .and_then(|value| value.as_array())
        .map(|ids| ids.iter().filter_map(|id| id.as_i64()).collect())
        .unwrap_or_default();

    if primary <= 0 || secondary <= 0 || selected_perk_ids.is_empty() {
        return Err(format!(
            "incomplete rune page (primary={}, secondary={}, perks={})",
            primary,
            secondary,
            selected_perk_ids.len()
        ));
    }

    let raw_name = page
        .get("name")
        .and_then(|value| value.as_str())
        .unwrap_or("OP.GG Runes");
    let name = if raw_name.starts_with(OPGG_PREFIX) {
        raw_name.to_string()
    } else {
        format!("{} {}", OPGG_PREFIX, raw_name)
    };

    let deleted = delete_opgg_perk_pages(lcu).await;

    let body = json!({
        "name": name,
        "primaryStyleId": primary,
        "subStyleId": secondary,
        "selectedPerkIds": selected_perk_ids,
        "current": true,
    });

    let text = lcu
        .request("POST", "/lol-perks/v1/pages", Some(&body))
        .await?;
    let page_id = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| value.get("id").and_then(|id| id.as_i64()));

    Ok(AutoOutcome::done(
        "runes",
        match page_id {
            Some(id) => format!("created '{}' (id {}, removed {})", name, id, deleted),
            None => format!("created '{}' (removed {})", name, deleted),
        },
    ))
}

/// Delete every `OP.GG*` page and return how many deletions succeeded.
async fn delete_opgg_perk_pages(lcu: &Lcu) -> usize {
    let pages = match lcu.get_json("/lol-perks/v1/pages").await {
        Ok(pages) => pages,
        Err(_) => return 0,
    };
    let Some(list) = pages.as_array() else {
        return 0;
    };

    let mut deleted = 0usize;
    for page in list {
        let name = page
            .get("name")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if !name.starts_with(OPGG_PREFIX) {
            continue;
        }
        // Never try to remove a Riot-owned readonly page.
        if page.get("isDeletable").and_then(|value| value.as_bool()) == Some(false) {
            continue;
        }
        let Some(id) = page.get("id").and_then(|value| value.as_i64()) else {
            continue;
        };
        let path = format!("/lol-perks/v1/pages/{}", id);
        if lcu.request("DELETE", &path, None).await.is_ok() {
            deleted += 1;
        }
    }
    deleted
}

// ---------------------------------------------------------------------------
// Summoner spells
// ---------------------------------------------------------------------------

/// Push the recommended spells using the store default key order (`F` first).
///
/// Kept as the two-argument form required by the poll loop; prefer
/// [`apply_spells_with`] so `spellLocation` is honoured.
pub async fn apply_spells(lcu: &Lcu, data: &Value) -> Result<AutoOutcome, String> {
    apply_spells_with(lcu, data, &AutoSettings::default()).await
}

/// Push the recommended spells, honouring `lol.autoSettings.spellLocation`.
///
/// `champion::best_spells` returns `(first, second)` in OP.GG display order;
/// `D` maps `first -> spell1Id`, `F` swaps so `first -> spell2Id`.
pub async fn apply_spells_with(
    lcu: &Lcu,
    data: &Value,
    settings: &AutoSettings,
) -> Result<AutoOutcome, String> {
    let (first, second) = champion::best_spells(data)
        .ok_or_else(|| "no summoner spells in champion data".to_string())?;

    if first <= 0 || second <= 0 {
        return Err(format!("invalid spells ({}, {})", first, second));
    }

    let (spell1, spell2) = match settings.spell_location {
        SpellLocation::D => (first, second),
        SpellLocation::F => (second, first),
    };

    lcu.apply_spells(spell1, spell2).await?;

    Ok(AutoOutcome::done(
        "spells",
        format!(
            "spell1Id={} spell2Id={} ({} first)",
            spell1,
            spell2,
            settings.spell_location.as_str().to_uppercase()
        ),
    ))
}

// ---------------------------------------------------------------------------
// Item sets
// ---------------------------------------------------------------------------

/// Replace the `OP.GG ...` item set with the build from `data`.
///
/// Flow:
/// 1. `GET /lol-item-sets/v1/item-sets/{summonerId}/sets` — the full container
///    (`{ accountId, itemSets: [...], timestamp, uid }`).
/// 2. Drop every set whose title starts with `OP.GG`.
/// 3. Append the new set with `priority: true`.
/// 4. `PUT` the **whole** container back.
pub async fn apply_items(
    lcu: &Lcu,
    data: &Value,
    summoner_id: i64,
    champion_name: &str,
) -> Result<AutoOutcome, String> {
    if summoner_id <= 0 {
        return Err("missing summonerId for item sets".to_string());
    }

    let mut set = match champion::item_set(data, champion_name) {
        Value::Object(map) => map,
        _ => return Err("champion::item_set did not return an object".to_string()),
    };
    if set
        .get("blocks")
        .and_then(|value| value.as_array())
        .map(|blocks| blocks.is_empty())
        .unwrap_or(true)
    {
        return Ok(AutoOutcome::skipped("items", "no recommended items"));
    }
    // Always win the "recommended" slot in the in-game shop.
    set.insert("priority".to_string(), Value::Bool(true));
    let title = set
        .get("title")
        .and_then(|value| value.as_str())
        .unwrap_or("OP.GG")
        .to_string();
    let new_set = Value::Object(set);

    let path = format!("/lol-item-sets/v1/item-sets/{}/sets", summoner_id);

    // A missing container (fresh account / 404) gets a minimal but valid one.
    // NOTE: ideally `Lcu` would expose a typed item-set accessor; it does not,
    // so the shape is rebuilt here from the documented payload.
    let mut container = match lcu.get_json(&path).await {
        Ok(value) if value.is_object() => value,
        Ok(_) | Err(_) => json!({
            "accountId": summoner_id,
            "itemSets": [],
            "timestamp": 0,
            "uid": "",
        }),
    };

    let mut kept: Vec<Value> = Vec::new();
    let mut replaced = 0usize;
    let existing = container
        .get("itemSets")
        .and_then(|value| value.as_array())
        .cloned()
        .unwrap_or_default();
    for candidate in existing {
        if is_opgg_item_set(&candidate) {
            replaced += 1;
        } else {
            kept.push(candidate);
        }
    }
    kept.push(new_set);

    match &mut container {
        Value::Object(map) => {
            map.insert("itemSets".to_string(), Value::Array(kept));
        }
        other => *other = json!({ "itemSets": [] }),
    }

    lcu.request("PUT", &path, Some(&container)).await?;

    Ok(AutoOutcome::done(
        "items",
        format!("pushed '{}' (replaced {})", title, replaced),
    ))
}

/// Usable id for the item-set path, derived from `Lcu::summoner`.
///
/// NOTE: `Lcu` has no dedicated accessor for this, so it is read from the
/// existing `summoner: Option<Value>` field. Falls back to `accountId` for very
/// old clients and accepts numeric strings.
pub fn summoner_id(summoner: &Option<Value>) -> Option<i64> {
    let summoner = summoner.as_ref()?;
    let number = |value: &Value| -> Option<i64> {
        value
            .as_i64()
            .or_else(|| value.as_u64().map(|number| number as i64))
            .or_else(|| value.as_str().and_then(|text| text.parse::<i64>().ok()))
    };
    let direct = summoner
        .get("summonerId")
        .and_then(number)
        .or_else(|| summoner.get("accountId").and_then(number));
    direct.filter(|id| *id > 0)
}

/// Best-effort champion display name (for the item set title).
///
/// NOTE: `Lcu` has no champion-name lookup; this reads the local game-data
/// asset bundle. Any failure falls back to the numeric id, which is still a
/// valid title.
pub async fn champion_name(lcu: &Lcu, champion_id: i64) -> String {
    if champion_id > 0 {
        if let Ok(summary) = lcu
            .get_json("/lol-game-data/assets/v1/champion-summary.json")
            .await
        {
            if let Some(entries) = summary.as_array() {
                if let Some(entry) = entries.iter().find(|entry| {
                    entry.get("id").and_then(|value| value.as_i64()) == Some(champion_id)
                }) {
                    if let Some(name) = entry.get("name").and_then(|value| value.as_str()) {
                        if !name.is_empty() && name != "None" {
                            return name.to_string();
                        }
                    }
                }
            }
        }
    }
    champion_id.to_string()
}

// ---------------------------------------------------------------------------
// Auto accept
// ---------------------------------------------------------------------------

/// Accept the ready check once, when the user enabled it and the state is
/// `InProgress`. Already-accepted queues and "not in queue" (404 / empty body)
/// are returned as `Ok(skipped)` so the caller only logs real failures.
pub async fn maybe_auto_accept(lcu: &Lcu, settings: &AutoSettings) -> Result<AutoOutcome, String> {
    if !settings.auto_accept {
        return Ok(AutoOutcome::skipped("auto-accept", "disabled"));
    }

    let ready = match lcu.get_json("/lol-matchmaking/v1/ready-check").await {
        Ok(ready) => ready,
        Err(error) => return Ok(AutoOutcome::skipped("auto-accept", error)),
    };

    let state = ready
        .get("state")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if state != "InProgress" {
        return Ok(AutoOutcome::skipped(
            "auto-accept",
            format!("ready-check state '{}'", state),
        ));
    }

    let response = ready
        .get("playerResponse")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if response == "Accepted" {
        return Ok(AutoOutcome::skipped("auto-accept", "already accepted"));
    }

    lcu.accept_ready_check().await?;
    Ok(AutoOutcome::done("auto-accept", "ready check accepted"))
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn is_opgg_item_set(set: &Value) -> bool {
    set.get("title")
        .and_then(|value| value.as_str())
        .map(|title| title.starts_with(OPGG_PREFIX))
        .unwrap_or(false)
}

fn has_item_blocks(data: &Value) -> bool {
    champion::item_set(data, "_")
        .get("blocks")
        .and_then(|value| value.as_array())
        .map(|blocks| !blocks.is_empty())
        .unwrap_or(false)
}

/// Stable FNV-1a hash over the canonical JSON, so "did the build change?" is
/// comparable across ticks (unlike `DefaultHasher`, it is version-stable).
fn hash_value(value: &Value) -> u64 {
    let text = serde_json::to_string(value).unwrap_or_default();
    if text.is_empty() || text == "null" {
        return 0;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Look a key up either as a flat dotted key (`"a.b.c"`) or as a nested path.
fn pick_path<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    if let Some(found) = value.get(key) {
        return Some(found);
    }
    let mut current = value;
    for part in key.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}

/// Lenient boolean read: accepts `true`, `"true"`, `"1"` and non-zero numbers.
fn flag_of(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => {
            let text = text.trim().to_ascii_lowercase();
            text == "true" || text == "1"
        }
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        _ => false,
    }
}
