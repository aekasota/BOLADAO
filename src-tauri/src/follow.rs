//! Scheduled collection checks are independent of the webview. Never hold SQLite over network I/O.
use crate::{ipc::AppState, probe::PlaylistEntryPreview, queue::EnqueueRequest};
use chrono::{Datelike, Local, TimeZone};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Weak},
};
type Gate = tokio::sync::Mutex<()>;

/// The source guard spans a check. A second guard serializes only the remote
/// page request on the same platform. Neither map retains removed sources.
fn gate(key: String) -> Arc<Gate> {
    static GATES: LazyLock<parking_lot::Mutex<HashMap<String, Weak<Gate>>>> =
        LazyLock::new(Default::default);
    let mut entries = GATES.lock();
    if let Some(existing) = entries.get(&key).and_then(Weak::upgrade) {
        return existing;
    }
    entries.retain(|_, refcount| refcount.strong_count() > 0);
    let guard = Arc::new(Gate::new(()));
    entries.insert(key, Arc::downgrade(&guard));
    guard
}

#[test]
fn checks_share_only_their_own_source_and_site() {
    let source = gate("source:alpha".into());
    let _lease = source.try_lock().unwrap();
    assert!(gate("source:alpha".into()).try_lock().is_err());
    assert!(gate("source:beta".into()).try_lock().is_ok());
    let site = gate("platform:test".into());
    let page = site.try_lock().unwrap();
    assert!(gate("platform:test".into()).try_lock().is_err());
    drop(page);
    assert!(gate("platform:test".into()).try_lock().is_ok());
}

use tauri::{AppHandle, Emitter, Manager};

fn folded(s: &str) -> String {
    crate::i18n::fold(s)
}
pub(crate) fn identity(item: &Value) -> &str {
    item["id"]
        .as_str()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            item["url"]
                .as_str()
                .unwrap_or("")
                .split('#')
                .next()
                .unwrap_or("")
        })
}
pub(crate) fn zone_offset(ms: i64) -> Option<i32> {
    Some(
        chrono::DateTime::from_timestamp_millis(ms)?
            .with_timezone(&Local)
            .offset()
            .local_minus_utc(),
    )
}
pub(crate) fn next(f: &Value, now: i64) -> i64 {
    if let Some(days) = f["days"].as_array().filter(|v| !v.is_empty()) {
        let minute = f["at"].as_u64().unwrap_or(540).min(1439) as u32;
        let mut day = Local.timestamp_millis_opt(now).unwrap().date_naive();
        for _ in 0..8 {
            if days.contains(&json!(day.weekday().num_days_from_sunday())) {
                let wall = day.and_hms_opt(minute / 60, minute % 60, 0).unwrap();
                // A skipped wall time moves to the first valid minute. An ambiguous hour runs once.
                for offset in 0..=180 {
                    if let Some(instant) = Local
                        .from_local_datetime(&(wall + chrono::Duration::minutes(offset)))
                        .earliest()
                    {
                        if instant.timestamp_millis() > now {
                            return instant.timestamp_millis();
                        }
                        break;
                    }
                }
            }
            day = day.succ_opt().unwrap();
        }
    }
    now + f["interval"].as_i64().unwrap_or(60).clamp(15, 525600) * 60000
}
fn merge(f: &mut Value, items: Vec<PlaylistEntryPreview>, now: i64) -> Result<(), String> {
    let mut seen: HashSet<String> =
        serde_json::from_value(f["seen"].clone()).map_err(|_| "seen")?;
    let include = folded(f["include"].as_str().unwrap_or_default());
    let exclude = folded(f["exclude"].as_str().unwrap_or_default());
    let min = f["min"].as_f64().unwrap_or_default();
    let max = f["max"].as_f64().unwrap_or_default();
    let baseline = f["baseline"] == true;
    for mut entry in items {
        if baseline {
            let item = json!(entry);
            let key = identity(&item).to_owned();
            if !key.is_empty() && seen.insert(key.clone()) {
                f["seen"].as_array_mut().ok_or("seen")?.push(json!(key));
            }
            continue;
        }
        if (min > 0. || max > 0.) && entry.duration_s.is_none()
            || f["since"].as_str().is_some_and(|s| !s.is_empty()) && entry.published.is_none()
        {
            f["unknown"] = json!(f["unknown"].as_u64().unwrap_or(0) + 1);
            continue;
        }
        let name = folded(&entry.title);
        if !entry.url.starts_with("https://") && !entry.url.starts_with("http://")
            || entry.is_premiere && f["premieres"].as_bool().unwrap_or(f["live"] == true) == false
            || !entry.is_premiere && entry.is_live && f["live"] != true
            || entry.is_short && f["shorts"] != true
            || !name.contains(&include)
            || !exclude.is_empty() && name.contains(&exclude)
            || min > 0. && entry.duration_s.is_none_or(|n| n < min)
            || max > 0. && entry.duration_s.is_none_or(|n| n > max)
            || f["since"]
                .as_str()
                .is_some_and(|s| !s.is_empty() && entry.published.as_deref().is_none_or(|v| v < s))
        {
            continue;
        }
        entry.thumb_url = None;
        let item = json!(entry);
        let id = identity(&item).to_string();
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        f["seen"].as_array_mut().ok_or("seen")?.push(json!(id));
        f["pending"].as_array_mut().ok_or("pending")?.push(item);
    }
    f["last"] = json!(now);
    f["next"] = json!(next(f, now));
    f["failed"] = json!(false);
    f["failures"] = json!(0);
    Ok(())
}
fn failed(f: &mut Value, now: i64) {
    let count = f["failures"].as_u64().unwrap_or(0).min(5);
    f["next"] = json!(now + (900000i64 << count));
    f["failed"] = json!(true);
    f["failures"] = json!(count + 1);
}

fn reserve(row: &mut Value, item: &Value) -> uuid::Uuid {
    if row["reservation"]["key"] == identity(item) {
        if let Some(id) = row["reservation"]["job"]
            .as_str()
            .and_then(|s| s.parse().ok())
        {
            return id;
        }
    }
    let id = uuid::Uuid::new_v4();
    row["reservation"] = json!({"key":identity(item),"job":id});
    id
}
fn record_page(
    row: &mut Value,
    page: crate::probe::CollectionPage,
    now: i64,
) -> Result<bool, String> {
    let cursor = &row["cursor"];
    let start = cursor["start"].as_u64().unwrap_or(1);
    // Adjacent pages can start with the same video or an unavailable slot.
    // Compare only with the extra position read at the preceding boundary.
    if start > 1 && cursor["anchor"] != page.first {
        // A reorder, insertion or removal has invalidated positional pagination.
        // Revisit from the first page, retaining all known and pending identities.
        row["cursor"] = Value::Null;
        return Err("shifted".into());
    }
    if start == 1 {
        row["unknown"] = json!(0);
    }
    let last = row["last"].clone();
    merge(row, page.entries, now)?;
    row["reason"] = Value::Null;
    row["checkedAt"] = json!(now);
    row["retryAt"] = Value::Null;
    if let Some(start) = page.next {
        row["cursor"] = json!({"start":start,"anchor":page.anchor});
        row["last"] = last;
        row["next"] = json!(now + 15000);
        return Ok(false);
    }
    row["cursor"] = Value::Null;
    row["baseline"] = json!(false);
    row["positions"] = json!(start - 1 + page.count as u64);
    Ok(true)
}
/// A page that could not be read: the row returns to its state before the request, except
/// after a shift, when the cursor is gone too.
fn fail_step(row: &mut Value, before: &Value, code: &str, now: i64) {
    if code == "shifted" {
        // The collection shrank or moved behind the cursor: the next check starts over.
        row["cursor"] = Value::Null;
    } else {
        *row = before.clone()
    }
    failure(row, code, now);
}

/// The source without `key` among its pending items, recorded in the history as failed.
pub(crate) fn without_item(row: &Value, key: &str) -> Value {
    let mut next = row.clone();
    if let Some(pending) = next["pending"].as_array_mut() {
        pending.retain(|item| identity(item) != key);
    }
    next["_resolved"] = json!({"key": key, "state": "failed"});
    next
}

/// A source address the queue can check: a supported web page outside DRM services.
pub(crate) fn valid_follow_url(url: &str) -> bool {
    url::Url::parse(url)
        .is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        && crate::classify::classify_url(url).is_ok_and(|c| !c.is_drm)
}

fn failure(row: &mut Value, code: &str, now: i64) {
    failed(row, now);
    row["checkedAt"] = json!(now);
    row["reason"] = json!(code);
    if code == "auth_required" {
        row["paused"] = json!(true)
    }
    if code == "http_429" {
        row["retryAt"] = row["next"].clone()
    }
}
/// A page that was read but could not be saved (a read-only or full database) is not fetched
/// again for this long: the source stays due, and every scheduler pass would ask the site again.
const UNSAVED_HOLD: i64 = 15 * 60_000;
static UNSAVED: LazyLock<parking_lot::Mutex<HashMap<String, i64>>> =
    LazyLock::new(Default::default);
fn hold_unsaved(id: &str, now: i64) {
    UNSAVED.lock().insert(id.to_owned(), now + UNSAVED_HOLD);
}
fn held(id: &str, now: i64) -> bool {
    let mut holds = UNSAVED.lock();
    holds.retain(|_, until| *until > now);
    holds.contains_key(id)
}

/// Whether a check that waited for the source finds its request already answered: a later
/// check finished the collection or failed. A page saved with more to read answers nothing, so
/// a manual check that waited behind a scheduled page reads the rest at once.
fn answered(row: &Value, requested: i64) -> bool {
    row["checkedAt"].as_i64().is_some_and(|n| n >= requested)
        && (row["cursor"].is_null() || !row["reason"].is_null())
}

pub async fn check(app: AppHandle, id: String, manual: bool) -> Result<(), String> {
    let source = gate(format!("source:{id}"));
    let now = || chrono::Utc::now().timestamp_millis();
    let requested = now();
    if !manual && held(&id, requested) {
        return Ok(());
    }
    let _source = source.lock().await;
    let state = app.state::<AppState>();
    let queue = &state.queue;
    let mut row = queue.scan_source(&id)?.ok_or("removed")?;
    if row["paused"] != false
        || answered(&row, requested)
        || row["retryAt"].as_i64().is_some_and(|n| n > now())
        || !manual && row["next"].as_i64().is_none_or(|n| n > now())
    {
        return Ok(());
    }
    if !manual
        && state.settings.read().agenda.skip_missed
        && row["cursor"].is_null()
        && row["baseline"] != true
        && row["retryAt"].is_null()
        && row["next"].as_i64().is_some_and(|v| v + 300000 < now())
    {
        let before = row.clone();
        row["next"] = json!(next(&row, now()));
        row["skippedAt"] = json!(now());
        queue.append_page(&id, &before, &mut row)?;
        let _ = app.emit_to("main", "follow:changed", ());
        return Ok(());
    }
    // A source that cannot be checked still moves its next check forward, so it never stays
    // first in line and starves the others.
    let Some(url) = row["url"]
        .as_str()
        .filter(|u| valid_follow_url(u))
        .map(str::to_owned)
    else {
        let before = row.clone();
        failure(&mut row, "url", now());
        queue.append_page(&id, &before, &mut row)?;
        let _ = app.emit_to("main", "follow:changed", ());
        return Ok(());
    };
    let site = crate::classify::classify_url(&url)
        .map(|c| c.platform_id)
        .unwrap_or_default();
    let platform = gate(format!(
        "platform:{}",
        if site == "youtube_music" {
            "youtube"
        } else {
            &site
        }
    ));
    loop {
        let before = row.clone();
        let start = row["cursor"]["start"].as_u64().unwrap_or(1) as u32;
        let result = {
            let _page = platform.lock().await;
            if (!manual && state.gamemode.status().active)
                || queue.scan_source(&id)?.as_ref() != Some(&before)
            {
                return Ok(());
            }
            crate::ipc::refresh_collection(state.clone(), url.clone(), Some(start)).await
        };
        let step = result.and_then(|page| record_page(&mut row, page, now()));
        if let Err(ref code) = step {
            fail_step(&mut row, &before, code, now());
        }
        if row["days"].as_array().is_some_and(|days| !days.is_empty()) {
            row["zoneOffset"] = json!(row["next"].as_i64().and_then(zone_offset));
        }
        // Save the cursor, seen set and pending rows in the same SQLite write.
        // Compare against the pre-request revision so edits win over stale pages.
        let added = match queue.append_page(&id, &before, &mut row) {
            Ok(added) => added,
            Err(e) => {
                // An edit made meanwhile wins; anything else is the database refusing the write.
                if e != "changed" {
                    hold_unsaved(&id, now());
                }
                return Err(e);
            }
        };
        if step.is_ok() && before["baseline"] != true {
            if added > 0 {
                let _ = app.emit_to(
                    "main",
                    "follow:arrivals",
                    json!({"id":uuid::Uuid::new_v4(),"count":added}),
                );
            }
        }
        let _ = app.emit_to("main", "follow:changed", ());
        match step {
            Err(_) => return Ok(()),
            Ok(true) => break,
            Ok(false) if !manual || state.gamemode.status().active => return Ok(()),
            _ => {}
        }
        tokio::time::sleep(std::time::Duration::from_millis(450)).await;
        if queue.scan_source(&id)?.as_ref() != Some(&row) {
            return Ok(());
        }
    }
    if row["automatic"] != true {
        return Ok(());
    }
    // A spec every item would trip over stops the source; it is the source's own problem.
    let spec = serde_json::from_value::<crate::spec::DownloadSpec>(row["spec"].clone())
        .map_err(|_| "spec".to_string())
        .and_then(|spec| crate::queue::admit(spec, false, None).map(|_| ()));
    if spec.is_err() {
        let before = row.clone();
        failure(&mut row, "spec", now());
        queue.append_page(&id, &before, &mut row)?;
        let _ = app.emit_to("main", "follow:changed", ());
        return Ok(());
    }
    let mut failed = HashSet::new();
    while let Some(item) = queue.follow_page(&id, None)?["items"]
        .as_array()
        .and_then(|a| a.first())
        .cloned()
    {
        if state.gamemode.status().active || !state.settings.read().agenda.current().0 {
            break;
        }
        let before = row.clone();
        let missing = row["presetId"].as_str().is_some_and(|preset| {
            !crate::ipc::get_presets(state.clone())
                .iter()
                .any(|p| p.id == preset)
        });
        if missing {
            failure(&mut row, "preset", now());
            queue.append_page(&id, &before, &mut row)?;
            break;
        }
        if approve(&state, &id, &row, &item).is_err() {
            if queue.scan_source(&id)?.as_ref() != Some(&before) {
                break;
            }
            // Only this item fails: it goes to the history as failed and the rest follows.
            let Some(full) = queue.follow_row(&id)? else {
                break;
            };
            if !failed.insert(identity(&item).to_owned()) {
                break;
            }
            let next = without_item(&full, identity(&item));
            queue.patch_follow(&id, Some(next), Some(&full))?;
            row = queue.scan_source(&id)?.ok_or("removed")?;
            continue;
        }
        row = queue.scan_source(&id)?.ok_or("removed")?;
        if row["paused"] == true || row["automatic"] != true {
            break;
        }
        tokio::task::yield_now().await;
    }
    let _ = app.emit_to("main", "follow:changed", ());
    Ok(())
}
fn approve(state: &AppState, id: &str, row: &Value, item: &Value) -> Result<(), String> {
    let mut req:EnqueueRequest=serde_json::from_value(json!({
            "url":item["url"],"title":item["title"],"channel_or_artist":item["uploader"],"duration_s":item["duration_s"],
            "spec":row["spec"],"high_priority":false,"force_duplicate":false,"playlist_index":item["index"],
            "collection_url":row["url"],"group_title":row["title"]
        })).map_err(|_|"spec")?;
    req.spec.extra_ytdlp_args.clear();

    let reserved = reserve(&mut json!({"reservation":row["reservation"]}), item);
    state
        .queue
        .enqueue_resolved(req, reserved, Some((id, row, identity(item))))?;
    Ok(())
}

/// Runs a database step on a worker: a check saving a long page holds the same connection, and
/// the thread that runs the command must never wait for it.
async fn on_store<T: Send + 'static>(
    app: AppHandle,
    step: impl FnOnce(&crate::queue::QueueManager) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || step(&app.state::<AppState>().queue))
        .await
        .map_err(|_| "worker".to_string())?
}

#[tauri::command]
pub async fn follow_summaries(app: AppHandle) -> Result<Vec<Value>, String> {
    on_store(app, |queue| queue.follow_summaries()).await
}
#[tauri::command]
pub async fn follow_page(
    app: AppHandle,
    id: String,
    after: Option<(i64, i64)>,
) -> Result<Value, String> {
    on_store(app, move |queue| queue.follow_page(&id, after)).await
}
#[tauri::command]
pub async fn review_follow(
    app: AppHandle,
    id: String,
    keys: Vec<String>,
    all: Option<bool>,
    review_version: Option<String>,
    skip: bool,
    add: Vec<Value>,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let queue = &state.queue;
        let mut row = if all == Some(true) {
            queue.confirmed_review(&id, review_version.as_deref())?
        } else {
            queue.follow_row(&id)?.ok_or("removed")?
        };
        if !add.is_empty() || skip {
            let before = row.clone();
            if skip {
                row["pending"]
                    .as_array_mut()
                    .ok_or("pending")?
                    .retain(|v| !keys.iter().any(|k| k == identity(v)));
            }
            for item in add {
                let key = identity(&item);
                if key.is_empty() {
                    return Err("identity".to_string());
                }
                if !row["seen"]
                    .as_array()
                    .ok_or("seen")?
                    .iter()
                    .any(|k| k == key)
                {
                    row["seen"].as_array_mut().unwrap().push(json!(key));
                }
                if !row["pending"]
                    .as_array()
                    .ok_or("pending")?
                    .iter()
                    .any(|v| identity(v) == key)
                {
                    row["pending"].as_array_mut().unwrap().push(item);
                }
                row["automatic"] = json!(false);
            }
            queue.patch_follow(&id, Some(row), Some(&before))?;
        } else {
            if row["paused"] == true {
                return Err("paused".into());
            }
            let selected: HashSet<_> = keys.iter().map(String::as_str).collect();
            for item in row["pending"].as_array().ok_or("pending")? {
                if all == Some(true) || selected.contains(identity(item)) {
                    approve(&state, &id, &row, item)?;
                }
            }
        }
        let _ = app.emit_to("main", "follow:changed", ());
        Ok(())
    })
    .await
    .map_err(|_| "worker".to_string())?
}
#[tauri::command]
pub async fn check_follow(app: AppHandle, id: String) -> Result<(), String> {
    check(app, id, true).await
}
#[tauri::command]
pub async fn patch_follow(app: AppHandle, id: String, patch: Option<Value>) -> Result<(), String> {
    on_store(app, move |queue| queue.patch_follow(&id, patch, None)).await
}
#[tauri::command]
pub async fn follow_history(app: AppHandle, id: String, offset: u32) -> Result<Vec<Value>, String> {
    on_store(app, move |queue| queue.follow_history(&id, offset)).await
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mixed_collection_survives_reload() {
        let mut f = json!({"seen":(0..150).map(|i|i.to_string()).collect::<Vec<_>>(),"pending":[],"include":"musica","interval":15});
        let items: Vec<_> = (0..163)
            .rev()
            .map(|i| PlaylistEntryPreview {
                index: i,
                id: i.to_string(),
                url: format!("https://example.org/{i}"),
                title: "Música".into(),
                uploader: None,
                duration_s: Some(3.),
                published: None,
                thumb_url: Some("private".into()),
                is_live: false,
                is_premiere: false,
                is_short: false,
            })
            .collect();
        merge(&mut f, items.clone(), 0).unwrap();
        assert_eq!(f["pending"].as_array().unwrap().len(), 13);
        let mut again: Value = serde_json::from_str(&f.to_string()).unwrap();
        merge(&mut again, items, 1).unwrap();
        assert_eq!(f["pending"], again["pending"]);
        assert!(!again.to_string().contains("private"));
        assert_eq!(again["next"], 900001);
        failed(&mut again, 10);
        failed(&mut again, 20);
        assert_eq!(again["next"], 1800020);
    }
}

#[cfg(test)]
mod pagination_tests {
    use super::*;
    fn page(start: u32, end: u32, more: bool) -> crate::probe::CollectionPage {
        let entries = (start..end)
            .map(|i| PlaylistEntryPreview {
                index: i,
                id: i.to_string(),
                url: format!("https://example.org/watch/{i}"),
                title: "Exemplo".into(),
                duration_s: Some(10.),
                published: Some("2026-01-01".into()),
                uploader: None,
                thumb_url: None,
                is_premiere: false,
                is_short: false,
                is_live: false,
            })
            .collect();
        crate::probe::CollectionPage {
            title: String::new(),
            source: String::new(),
            entries,
            first: start.to_string(),
            anchor: more.then(|| end.to_string()),
            next: more.then_some(end),
            count: end - start,
        }
    }
    #[test]
    fn baseline_never_enqueues_and_premieres_are_independent() {
        let mut row = json!({"baseline":true,"automatic":true,"seen":[],"pending":[]});
        record_page(&mut row, page(1, 101, true), 1).unwrap();
        record_page(&mut row, page(101, 160, false), 2).unwrap();
        assert_eq!(row["pending"], json!([]));
        assert_eq!(row["seen"].as_array().unwrap().len(), 159);
        row["premieres"] = json!(true);
        let mut p = page(160, 162, false);
        for item in &mut p.entries {
            item.is_live = true;
        }
        p.entries[0].is_premiere = true;
        record_page(&mut row, p, 3).unwrap();
        assert_eq!(row["pending"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn identical_first_items_do_not_restart_pagination() {
        let mut row = json!({"last":100,"seen":[],"pending":[]});
        let mut a = page(1, 101, true);
        a.anchor = Some("1".to_owned());
        let mut b = page(101, 201, true);
        b.first = "1".to_owned();
        b.entries[0] = a.entries[0].clone();
        assert!(!record_page(&mut row, a, 1000).unwrap());
        assert!(!record_page(&mut row, b, 2000).unwrap());
        assert_eq!(row["cursor"]["start"], 201);
        assert_eq!(row["seen"].as_array().unwrap().len(), 199);
        assert!(record_page(&mut row, page(201, 202, false), 3000).unwrap());
    }
    #[test]
    fn interrupted_page_and_reservation_survive_restart() {
        let mut row = json!({"last":100,"seen":(1..151).map(|i|i.to_string()).collect::<Vec<_>>(),"pending":[]});
        assert!(!record_page(&mut row, page(1, 101, true), 500).unwrap());
        failure(&mut row, "http_429", 1000);
        assert_eq!(row["last"], 100);
        assert_eq!(row["retryAt"], 901000);
        let mut next: Value = serde_json::from_str(&row.to_string()).unwrap();
        assert_eq!(next["cursor"]["start"], 101);
        assert!(record_page(&mut next, page(101, 164, false), 999000).unwrap());
        assert_eq!(next["positions"], 163);
        assert_eq!(next["pending"].as_array().unwrap().len(), 13);
        assert!(next["cursor"].is_null());
        let first = next["pending"][0].clone();
        let job = reserve(&mut next, &first);
        let mut restored: Value = serde_json::from_str(&next.to_string()).unwrap();
        assert_eq!(reserve(&mut restored, &first), job);
        assert_ne!(reserve(&mut restored, &json!({"id":"999"})), job);
    }
    #[test]
    fn a_collection_that_shrank_behind_the_cursor_starts_over() {
        let mut row = json!({"seen":[],"pending":[]});
        record_page(&mut row, page(1, 101, true), 1).unwrap();
        assert_eq!(row["cursor"]["start"], 101);
        // The page fetch itself reports the shift: nothing was recorded yet.
        let before = row.clone();
        fail_step(&mut row, &before, "shifted", 2);
        assert!(
            row["cursor"].is_null(),
            "the next check starts from the first page"
        );
        // Any other failure keeps the cursor to resume there.
        let mut other = before.clone();
        fail_step(&mut other, &before, "http_429", 3);
        assert_eq!(other["cursor"]["start"], 101);
    }

    #[test]
    fn a_check_that_waited_continues_a_collection_left_half_read() {
        let requested = 1_000;
        // A scheduled check read one page after the request: more pages remain.
        let mut row = json!({"seen":[],"pending":[]});
        record_page(&mut row, page(1, 101, true), requested + 5).unwrap();
        assert!(
            !answered(&row, requested),
            "the manual check reads the rest"
        );
        // A check that finished the collection after the request answers it.
        record_page(&mut row, page(101, 120, false), requested + 9).unwrap();
        assert!(answered(&row, requested));
        // So does one that failed after the request.
        let mut failed_row = json!({"seen":[],"pending":[]});
        record_page(&mut failed_row, page(1, 101, true), requested + 5).unwrap();
        failure(&mut failed_row, "network_transient", requested + 7);
        assert!(answered(&failed_row, requested));
        // Anything recorded before the request answers nothing.
        assert!(!answered(&row, requested + 10));
    }

    #[test]
    fn a_page_that_could_not_be_saved_is_not_fetched_again_at_once() {
        let id = format!("unsaved-{}", uuid::Uuid::new_v4());
        assert!(!held(&id, 1_000));
        hold_unsaved(&id, 1_000);
        assert!(held(&id, 1_000));
        assert!(held(&id, 1_000 + UNSAVED_HOLD - 1));
        assert!(!held(&id, 1_000 + UNSAVED_HOLD), "the hold ends");
        assert!(!held("another-source", 1_000));
    }

    #[test]
    fn a_failed_item_leaves_the_automatic_queue() {
        let row = json!({"id":"s","pending":[{"id":"A","title":"Um"},{"id":"B","title":"Dois"}],"seen":["A","B"]});
        let next = without_item(&row, "A");
        assert_eq!(next["pending"], json!([{"id":"B","title":"Dois"}]));
        assert_eq!(next["_resolved"], json!({"key":"A","state":"failed"}));
        assert_eq!(
            next["seen"], row["seen"],
            "it stays known, so it never returns"
        );
    }

    #[test]
    fn only_supported_pages_can_be_followed() {
        assert!(valid_follow_url("https://www.youtube.com/@canal/videos"));
        assert!(valid_follow_url(
            "https://www.youtube.com/playlist?list=PL123"
        ));
        for bad in [
            "",
            "canal",
            "file:///C:/Users/x",
            "javascript:alert(1)",
            "ftp://example.org/list",
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
        ] {
            assert!(!valid_follow_url(bad), "{bad}");
        }
    }

    #[test]
    fn shifted_pages_restart_without_losing_items() {
        let mut row = json!({"seen":[],"pending":[]});
        record_page(&mut row, page(1, 101, true), 1).unwrap();
        assert_eq!(
            record_page(&mut row, page(100, 140, false), 2),
            Err("shifted".into())
        );
        assert!(row["cursor"].is_null());
        record_page(&mut row, page(1, 101, true), 3).unwrap();
        record_page(&mut row, page(101, 114, false), 4).unwrap();
        assert_eq!(row["pending"].as_array().unwrap().len(), 113);
        failure(&mut row, "auth_required", 5);
        assert_eq!(row["paused"], true);
    }
}
