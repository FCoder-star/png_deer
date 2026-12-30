mod queue;

use pngdeer_desktop_core::{scan_report, validate_settings, ImportReport, Settings, Task};
use queue::{ClaimOutcome, Queue, Snapshot};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager, State};

const MAX_PREVIEW_CONCURRENCY: usize = 2;
const PREVIEW_BUDGET_BYTES: u64 = 192 * 1024 * 1024;
const MEMORY_REFRESH_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
struct PreviewBudgetState {
    active: usize,
    bytes: u64,
}

/// Bounds concurrent preview/thumbnail decoding without blocking on batch compression.
struct PreviewBudget {
    state: Mutex<PreviewBudgetState>,
    notify: Condvar,
}

impl PreviewBudget {
    fn new() -> Self {
        Self {
            state: Mutex::new(PreviewBudgetState::default()),
            notify: Condvar::new(),
        }
    }

    fn acquire(self: &Arc<Self>, estimated_bytes: u64) -> PreviewPermit {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while state.active >= MAX_PREVIEW_CONCURRENCY
            || (state.active > 0
                && state.bytes.saturating_add(estimated_bytes) > PREVIEW_BUDGET_BYTES)
        {
            state = self
                .notify
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        state.active += 1;
        state.bytes = state.bytes.saturating_add(estimated_bytes);
        PreviewPermit {
            budget: Arc::clone(self),
            bytes: estimated_bytes,
        }
    }

    fn reserved_bytes(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .bytes
    }
}

struct PreviewPermit {
    budget: Arc<PreviewBudget>,
    bytes: u64,
}

impl Drop for PreviewPermit {
    fn drop(&mut self) {
        let mut state = self
            .budget
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.active = state.active.saturating_sub(1);
        state.bytes = state.bytes.saturating_sub(self.bytes);
        self.budget.notify.notify_all();
    }
}

fn preview_memory_cost(task: &Task, max_side: Option<u32>) -> u64 {
    let pixels = u64::from(task.width) * u64::from(task.height);
    let max_dim = task.width.max(task.height);
    match (task.format.as_deref(), max_side) {
        // Small PNGs within max_side are passed through without decoding.
        (Some("png"), Some(side)) if max_dim <= side => task.bytes.saturating_mul(2),
        // JPEG/WebP thumbnails use decoder-side scaling, keeping decoded memory small.
        (Some("jpeg" | "webp"), Some(side)) if max_dim > side => {
            let scaled = u64::from(side) * u64::from(side);
            task.bytes.saturating_add(scaled.saturating_mul(12))
        }
        _ => task.bytes.saturating_add(pixels.saturating_mul(8)),
    }
}

struct MemoryMonitor {
    state: Mutex<(sysinfo::System, Option<Instant>, u64)>,
}

impl MemoryMonitor {
    fn new() -> Self {
        Self {
            state: Mutex::new((sysinfo::System::new(), None, 0)),
        }
    }

    fn available_memory(&self) -> u64 {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        if guard
            .1
            .is_none_or(|last| now.duration_since(last) >= MEMORY_REFRESH_INTERVAL)
        {
            guard.0.refresh_memory();
            guard.2 = guard.0.available_memory();
            guard.1 = Some(now);
        }
        guard.2
    }
}

struct DesktopState {
    queue: Arc<Mutex<Queue>>,
    queue_notify: Arc<Condvar>,
    cancel_scan: Arc<AtomicBool>,
    config: PathBuf,
    preview_budget: Arc<PreviewBudget>,
}

fn lock(state: &DesktopState) -> Result<std::sync::MutexGuard<'_, Queue>, String> {
    state
        .queue
        .lock()
        .map_err(|_| "任务状态异常，请重启应用".to_string())
}

fn publish(app: &tauri::AppHandle, queue: &mut Queue) {
    queue.revision += 1;
    let _ = app.emit("queue-update", queue.snapshot());
}

fn publish_meta(app: &tauri::AppHandle, queue: &mut Queue) {
    queue.revision += 1;
    let _ = app.emit("queue-meta", queue.meta());
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSettings {
    schema_version: u32,
    settings: Settings,
}

fn load_settings(path: &std::path::Path) -> Settings {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<StoredSettings>(&bytes).ok())
        .filter(|v| matches!(v.schema_version, 1..=3) && validate_settings(&v.settings).is_ok())
        .map(|mut v| {
            if v.schema_version < 3 {
                let s = &mut v.settings;
                if s.target.is_some()
                    || s.speed != "smart"
                    || s.fine_search
                    || s.jpeg != Default::default()
                    || s.webp != Default::default()
                {
                    s.mode = pngdeer_desktop_core::Mode::Custom;
                }
            }
            v.settings
        })
        .unwrap_or_default()
}

fn persist_settings(path: &std::path::Path, settings: &Settings) -> Result<(), String> {
    validate_settings(settings)?;
    let parent = path.parent().ok_or("设置目录无效")?;
    fs::create_dir_all(parent).map_err(|e| format!("无法保存设置：{e}"))?;
    let data = serde_json::to_vec_pretty(&StoredSettings {
        schema_version: 3,
        settings: settings.clone(),
    })
    .map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(&data)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path)
        .map_err(|e| format!("无法保存设置：{}", e.error))?;
    Ok(())
}

#[tauri::command]
fn get_snapshot(state: State<'_, DesktopState>) -> Result<Snapshot, String> {
    Ok(lock(&state)?.snapshot())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportResult {
    snapshot: Snapshot,
    report: ImportReport,
}

#[tauri::command]
async fn import_paths(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    paths: Vec<String>,
    settings: Settings,
) -> Result<ImportResult, String> {
    validate_settings(&settings)?;
    {
        let mut q = lock(&state)?;
        if q.running || q.scanning {
            return Err("请等待当前任务或扫描完成".into());
        }
        if settings.output_mode.as_deref() == Some("directory") {
            pngdeer_desktop_core::validate_output_directory(
                &q.tasks,
                settings.output_dir.as_deref().ok_or("请选择输出目录")?,
            )?;
        }
        q.scanning = true;
        state.cancel_scan.store(false, Ordering::Release);
        publish_meta(&app, &mut q);
    }
    let cancel = state.cancel_scan.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        scan_report(&paths, &settings, || cancel.load(Ordering::Acquire))
    })
    .await;
    let mut q = lock(&state)?;
    q.scanning = false;
    let mut scanned = match result {
        Ok(Ok(tasks)) => tasks,
        Ok(Err(e)) => {
            publish_meta(&app, &mut q);
            return Err(e);
        }
        Err(e) => {
            publish_meta(&app, &mut q);
            return Err(format!("扫描失败：{e}"));
        }
    };
    q.import_report(scanned.tasks, &mut scanned.report);
    publish(&app, &mut q);
    Ok(ImportResult {
        snapshot: q.snapshot(),
        report: scanned.report,
    })
}

#[tauri::command]
fn cancel_scan(state: State<'_, DesktopState>) {
    state.cancel_scan.store(true, Ordering::Release);
}

#[tauri::command]
fn check_output_directory(state: State<'_, DesktopState>, directory: String) -> Result<(), String> {
    let q = lock(&state)?;
    pngdeer_desktop_core::validate_output_directory(&q.tasks, &directory)
}

#[tauri::command]
fn start_queue(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    settings: Settings,
    confirm_overwrite: bool,
) -> Result<(), String> {
    validate_settings(&settings)?;
    let waiting_count = {
        let mut q = lock(&state)?;
        if q.running || q.scanning {
            return Err("任务或扫描已经运行".into());
        }
        let count = q.overwrite_count(&settings)?;
        if count > 0 && !confirm_overwrite {
            return Err(format!("CONFIRM_OVERWRITE:{count}"));
        }
        q.start(settings)?;
        publish_meta(&app, &mut q);
        q.waiting_count()
    };
    let queue = state.queue.clone();
    let queue_notify = state.queue_notify.clone();
    let preview_budget = state.preview_budget.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let max_workers = cores.clamp(1, 8);
        let max_png = (cores / 2).clamp(1, 2);
        let worker_count = waiting_count.clamp(1, max_workers);
        let index = pngdeer_desktop_core::OutputIndex::default();
        let memory = MemoryMonitor::new();
        std::thread::scope(|scope| {
            for _ in 0..worker_count {
                let (queue, queue_notify, preview_budget, index, memory, app) = (
                    &queue,
                    &queue_notify,
                    &preview_budget,
                    &index,
                    &memory,
                    &app,
                );
                scope.spawn(move || loop {
                    let available = memory
                        .available_memory()
                        .saturating_sub(preview_budget.reserved_bytes());
                    let claimed = {
                        let Ok(mut q) = queue.lock() else { break };
                        let was_running = q.running;
                        match q.claim_one(max_workers, max_png, available) {
                            ClaimOutcome::Task {
                                index: task_index,
                                task,
                                settings,
                                is_png,
                                cost,
                            } => {
                                delta(app, &mut q, [task_index]);
                                Some((task_index, task, settings, is_png, cost))
                            }
                            ClaimOutcome::Wait => {
                                let _ = queue_notify.wait_timeout(q, MEMORY_REFRESH_INTERVAL);
                                continue;
                            }
                            ClaimOutcome::Done => {
                                if was_running {
                                    publish_meta(app, &mut q);
                                    queue_notify.notify_all();
                                }
                                None
                            }
                        }
                    };
                    let Some((task_index, task, settings, is_png, cost)) = claimed else {
                        break;
                    };
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        pngdeer_desktop_core::process_indexed(
                            &task,
                            &settings,
                            confirm_overwrite,
                            index,
                        )
                    }))
                    .unwrap_or_else(|_| Err("压缩核心遇到异常，该文件处理失败".into()));
                    if let Ok(mut q) = queue.lock() {
                        let finished_queue = q.finish_and_release(task_index, is_png, cost, result);
                        delta(app, &mut q, [task_index]);
                        if finished_queue {
                            publish_meta(app, &mut q);
                        }
                        queue_notify.notify_all();
                    }
                });
            }
        });
    });
    Ok(())
}

fn delta(app: &tauri::AppHandle, q: &mut Queue, indices: impl IntoIterator<Item = usize>) {
    q.revision += 1;
    let changes: Vec<_> = indices.into_iter().map(|i| (i, &q.tasks[i])).collect();
    let _ = app.emit("queue-delta", (q.revision, changes));
}
#[tauri::command]
fn pause_queue(app: tauri::AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut q = lock(&state)?;
    if q.running && !q.stopping {
        q.paused = !q.paused;
        publish_meta(&app, &mut q);
        state.queue_notify.notify_all();
    }
    Ok(())
}
#[tauri::command]
fn requeue(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    id: String,
) -> Result<(), String> {
    let mut q = lock(&state)?;
    if q.running || q.scanning {
        return Err("请等待队列空闲".into());
    }
    let idx = q
        .tasks
        .iter()
        .position(|t| t.id == id)
        .ok_or("任务不存在")?;
    let t = &mut q.tasks[idx];
    if t.output_path.as_ref() == Some(&t.path) || t.status == "skipped" {
        return Err("请重新导入原图".into());
    }
    t.status = "waiting".into();
    t.error = None;
    t.output_path = None;
    t.output_bytes = None;
    t.strategy = None;
    t.outcome = None;
    t.elapsed_ms = None;
    t.output_bit_depth = None;
    q.frozen.remove(&id);
    delta(&app, &mut q, [idx]);
    Ok(())
}
#[tauri::command]
fn stop_queue(app: tauri::AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut q = lock(&state)?;
    if q.running {
        q.stopping = true;
    }
    publish_meta(&app, &mut q);
    state.queue_notify.notify_all();
    Ok(())
}

#[tauri::command]
fn retry_failed(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    reason: Option<String>,
) -> Result<(), String> {
    let mut q = lock(&state)?;
    q.retry(reason.as_deref())?;
    publish(&app, &mut q);
    Ok(())
}

#[tauri::command]
fn remove_task(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    id: String,
) -> Result<(), String> {
    let mut q = lock(&state)?;
    if q.running || q.scanning {
        return Err("请等待队列空闲".into());
    }
    q.frozen.remove(&id);
    if q.tasks
        .iter()
        .any(|t| t.id == id && t.status == "processing")
    {
        return Err("不能移除正在处理的文件".into());
    }
    q.tasks.retain(|t| t.id != id);
    publish(&app, &mut q);
    Ok(())
}

#[tauri::command]
fn clear_completed(app: tauri::AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut q = lock(&state)?;
    if q.running || q.scanning {
        return Err("请等待队列空闲".into());
    }
    q.tasks.retain(|t| t.status != "completed");
    let Queue { tasks, frozen, .. } = &mut *q;
    let ids: std::collections::HashSet<_> = tasks.iter().map(|t| &t.id).collect();
    frozen.retain(|id, _| ids.contains(id));
    publish(&app, &mut q);
    Ok(())
}

#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
    settings: Settings,
) -> Result<(), String> {
    persist_settings(&state.config, &settings)?;
    let mut q = lock(&state)?;
    q.settings = settings;
    publish_meta(&app, &mut q);
    Ok(())
}

fn task_path(state: &DesktopState, id: &str, output: bool) -> Result<String, String> {
    let q = lock(state)?;
    let task = q.tasks.iter().find(|t| t.id == id).ok_or("任务不存在")?;
    if output {
        task.output_path.clone().ok_or("暂无输出文件".into())
    } else {
        Ok(task.path.clone())
    }
}

#[tauri::command]
fn reveal_source(state: State<'_, DesktopState>, id: String) -> Result<(), String> {
    opener::reveal(task_path(&state, &id, false)?).map_err(|e| e.to_string())
}
#[tauri::command]
fn reveal_output(state: State<'_, DesktopState>, id: String) -> Result<(), String> {
    let path = task_path(&state, &id, true)?;
    opener::reveal(path).map_err(|e| format!("无法定位输出文件：{e}"))
}

#[tauri::command]
async fn preview_image(
    state: State<'_, DesktopState>,
    id: String,
    output: bool,
    full: Option<bool>,
    max_side: Option<u32>,
) -> Result<tauri::ipc::Response, String> {
    // Only task-owned paths can be read; previews are bounded and validated by the core.
    let task = lock(&state)?
        .tasks
        .iter()
        .find(|task| task.id == id)
        .cloned()
        .ok_or("任务不存在")?;
    let effective_max_side = if full.unwrap_or(false) {
        None
    } else {
        Some(max_side.unwrap_or(2048))
    };
    let estimated_bytes = preview_memory_cost(&task, effective_max_side);
    let preview_budget = state.preview_budget.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = preview_budget.acquire(estimated_bytes);
        let bytes = pngdeer_desktop_core::preview_task(&task, output, effective_max_side)?;
        // Every preview is normalized PNG, including JPEG/WebP full-size requests.
        if bytes.len() < 24 {
            return Err("预览数据无效".into());
        }
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let config = app.path().app_config_dir()?.join("settings.json");
            let settings = load_settings(&config);
            app.manage(DesktopState {
                queue: Arc::new(Mutex::new(Queue::new(settings))),
                queue_notify: Arc::new(Condvar::new()),
                cancel_scan: Arc::new(AtomicBool::new(false)),
                preview_budget: Arc::new(PreviewBudget::new()),
                config,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            import_paths,
            cancel_scan,
            start_queue,
            check_output_directory,
            pause_queue,
            requeue,
            stop_queue,
            retry_failed,
            remove_task,
            clear_completed,
            save_settings,
            reveal_source,
            reveal_output,
            preview_image
        ])
        .build(tauri::generate_context!())
        .expect("无法运行 PNGDeer Desktop")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                let state = app.state::<DesktopState>();
                if let Ok(q) = state.queue.lock() {
                    if q.running || q.scanning {
                        api.prevent_exit();
                        let _ = app.emit("exit-requested", ());
                    }
                };
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip_and_corruption_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let settings = Settings {
            target: Some(86.0),
            ..Default::default()
        };
        persist_settings(&path, &settings).unwrap();
        assert_eq!(load_settings(&path), settings);
        let updated = Settings {
            target: Some(92.0),
            ..Default::default()
        };
        persist_settings(&path, &updated).unwrap();
        assert_eq!(load_settings(&path), updated);
        fs::write(&path, b"broken").unwrap();
        assert_eq!(load_settings(&path), Settings::default());
    }
    #[test]
    fn migrate_only_nondefault_encoding_preferences_to_custom() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"schemaVersion":2,"settings":{"jpeg":{"quality":93}}}"#,
        )
        .unwrap();
        let mut settings = load_settings(&path);
        assert_eq!(settings.mode, pngdeer_desktop_core::Mode::Custom);
        assert_eq!(settings.jpeg.quality, 93);
        settings.mode = pngdeer_desktop_core::Mode::Smart;
        persist_settings(&path, &settings).unwrap();
        assert_eq!(load_settings(&path), settings);
    }
    #[test]
    fn legacy_settings_migrate_without_losing_output_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(
            &path,
            r#"{"schemaVersion":1,"settings":{"suffix":"_small","recursive":false}}"#,
        )
        .unwrap();
        let loaded = load_settings(&path);
        assert_eq!(loaded.suffix, "_small");
        assert!(!loaded.recursive);
        assert_eq!(loaded.jpeg.quality, 85);
        assert_eq!(loaded.webp.mode, "preserve");
        persist_settings(&path, &loaded).unwrap();
        let stored: StoredSettings = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        assert_eq!(stored.schema_version, 3);
    }

    #[test]
    fn preview_budget_allows_bounded_parallelism_and_releases_on_drop() {
        let budget = Arc::new(PreviewBudget::new());
        let p1 = budget.acquire(32 * 1024 * 1024);
        let p2 = budget.acquire(32 * 1024 * 1024);
        assert_eq!(budget.reserved_bytes(), 64 * 1024 * 1024);

        let waiting = Arc::clone(&budget);
        let acquired_third = Arc::new(AtomicBool::new(false));
        let acquired_flag = Arc::clone(&acquired_third);
        let handle = std::thread::spawn(move || {
            let _p3 = waiting.acquire(32 * 1024 * 1024);
            acquired_flag.store(true, Ordering::Release);
        });

        std::thread::sleep(Duration::from_millis(20));
        assert!(!acquired_third.load(Ordering::Acquire));

        drop(p1);
        handle.join().unwrap();
        assert!(acquired_third.load(Ordering::Acquire));
        assert_eq!(budget.reserved_bytes(), 32 * 1024 * 1024);
        drop(p2);
        assert_eq!(budget.reserved_bytes(), 0);
    }
}
