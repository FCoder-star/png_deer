mod queue;

use pngdeer_desktop_core::{scan_report, validate_settings, ImportReport, Settings};
use queue::{Queue, Snapshot};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager, State};

struct DesktopState {
    queue: Arc<Mutex<Queue>>,
    cancel_scan: Arc<AtomicBool>,
    config: PathBuf,
    image_gate: Arc<Mutex<()>>,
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
        publish(&app, &mut q);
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
            publish(&app, &mut q);
            return Err(e);
        }
        Err(e) => {
            publish(&app, &mut q);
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
    {
        let mut q = lock(&state)?;
        if q.running || q.scanning {
            return Err("任务或扫描已经运行".into());
        }
        let count = q.overwrite_count(&settings)?;
        if count > 0 && !confirm_overwrite {
            return Err(format!("CONFIRM_OVERWRITE:{count}"));
        }
        q.start(settings)?;
        publish(&app, &mut q);
    }
    let queue = state.queue.clone();
    let gate = state.image_gate.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let slots = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let index = pngdeer_desktop_core::OutputIndex::default();
        let mut system = sysinfo::System::new();
        loop {
            let guard = gate
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            system.refresh_memory();
            let batch = {
                let Ok(mut q) = queue.lock() else { break };
                let batch = q.claim(slots, system.available_memory());
                if !q.running {
                    publish(&app, &mut q);
                    break;
                }
                if !batch.is_empty() {
                    delta(&app, &mut q, batch.iter().map(|(i, _, _)| *i));
                }
                batch
            };
            if batch.is_empty() {
                drop(guard);
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            std::thread::scope(|scope| {
                for (i, task, settings) in batch {
                    let (index, queue, app) = (&index, &queue, &app);
                    scope.spawn(move || {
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
                            q.finish_at(i, result);
                            delta(app, &mut q, [i]);
                        }
                    });
                }
            });
        }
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
        publish(&app, &mut q)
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
    let t = q
        .tasks
        .iter_mut()
        .find(|t| t.id == id)
        .ok_or("任务不存在")?;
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
    publish(&app, &mut q);
    Ok(())
}
#[tauri::command]
fn stop_queue(app: tauri::AppHandle, state: State<'_, DesktopState>) -> Result<(), String> {
    let mut q = lock(&state)?;
    if q.running {
        q.stopping = true;
    }
    publish(&app, &mut q);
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
    publish(&app, &mut q);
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
    let gate = state.image_gate.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = gate
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let bytes = pngdeer_desktop_core::preview_task(
            &task,
            output,
            if full.unwrap_or(false) {
                None
            } else {
                Some(max_side.unwrap_or(2048))
            },
        )?;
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
                cancel_scan: Arc::new(AtomicBool::new(false)),
                image_gate: Arc::new(Mutex::new(())),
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
}
