use pngdeer_desktop_core::{ImportReport, Settings, Task};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub tasks: Vec<Task>,
    pub running: bool,
    pub stopping: bool,
    pub scanning: bool,
    pub settings: Settings,
    pub revision: u64,
}

pub struct Queue {
    pub tasks: Vec<Task>,
    pub running: bool,
    pub stopping: bool,
    pub scanning: bool,
    pub settings: Settings,
    pub revision: u64,
    frozen: HashMap<String, Settings>,
}

impl Queue {
    pub fn new(settings: Settings) -> Self {
        Self {
            tasks: Vec::new(),
            running: false,
            stopping: false,
            scanning: false,
            settings,
            revision: 0,
            frozen: HashMap::new(),
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            tasks: self.tasks.clone(),
            running: self.running,
            stopping: self.stopping,
            scanning: self.scanning,
            settings: self.settings.clone(),
            revision: self.revision,
        }
    }
    #[cfg(test)]
    pub fn import(&mut self, tasks: Vec<Task>) {
        self.import_report(tasks, &mut ImportReport::default());
    }
    pub fn import_report(&mut self, tasks: Vec<Task>, report: &mut ImportReport) {
        for task in tasks {
            if let Some(index) = self.tasks.iter().position(|t| t.id == task.id) {
                let old = &self.tasks[index];
                if old.fingerprint != task.fingerprint
                    || old.modified_ms != task.modified_ms
                    || old.bytes != task.bytes
                    || (old.status == "skipped" && task.status == "waiting")
                {
                    self.frozen.remove(&task.id);
                    self.tasks[index] = task;
                    report.updated += 1;
                } else {
                    report.duplicates += 1;
                }
            } else {
                self.frozen.remove(&task.id);
                self.tasks.push(task);
                report.added += 1;
            }
        }
    }
    pub fn overwrite_count(&self, settings: &Settings) -> Result<usize, String> {
        let mut count = 0;
        if settings.output_mode.as_deref() == Some("directory") {
            pngdeer_desktop_core::validate_output_directory(
                &self.tasks,
                settings.output_dir.as_deref().ok_or("请选择输出目录")?,
            )?;
        }
        for task in self.tasks.iter().filter(|t| t.status == "waiting") {
            let effective = self.frozen.get(&task.id).unwrap_or(settings);
            if effective.output_mode.as_deref() == Some("directory") {
                pngdeer_desktop_core::validate_output_directory(
                    &self.tasks,
                    effective.output_dir.as_deref().ok_or("请选择输出目录")?,
                )?;
            }
            if pngdeer_desktop_core::replaces_source(task, effective)? {
                count += 1;
            }
        }
        Ok(count)
    }
    pub fn start(&mut self, settings: Settings) -> Result<(), String> {
        if self.running || self.scanning {
            return Err("任务或扫描已经运行".into());
        }
        if !self.tasks.iter().any(|t| t.status == "waiting") {
            return Err("没有等待处理的图片".into());
        }
        for task in &self.tasks {
            if task.status == "waiting" {
                self.frozen
                    .entry(task.id.clone())
                    .or_insert_with(|| settings.clone());
            }
        }
        self.running = true;
        self.stopping = false;
        Ok(())
    }
    pub fn next(&mut self) -> Option<(Task, Settings)> {
        if !self.running {
            return None;
        }
        if self.stopping {
            self.running = false;
            self.stopping = false;
            return None;
        }
        if let Some(task) = self.tasks.iter_mut().find(|t| t.status == "waiting") {
            task.status = "processing".into();
            task.error = None;
            return Some((
                task.clone(),
                self.frozen
                    .get(&task.id)
                    .cloned()
                    .unwrap_or_else(|| self.settings.clone()),
            ));
        }
        self.running = false;
        None
    }
    pub fn finish(&mut self, id: &str, result: Result<Task, String>) {
        if let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) {
            match result {
                Ok(done) => *task = done,
                Err(error) => {
                    task.status = "failed".into();
                    task.error = Some(error);
                }
            }
        }
    }
    pub fn retry(&mut self) -> Result<(), String> {
        if self.running || self.scanning {
            return Err("请等待当前任务结束".into());
        }
        for task in &mut self.tasks {
            if task.status == "failed" {
                task.status = "waiting".into();
                task.error = None;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn task(id: &str) -> Task {
        Task {
            format: Some("png".into()),
            display_width: 1,
            display_height: 1,
            has_alpha: false,
            webp_encoding: None,
            id: id.into(),
            path: format!("/{id}.png"),
            name: id.into(),
            source_root: None,
            relative_path: None,
            bytes: 100,
            width: 1,
            height: 1,
            bit_depth: 8,
            modified_ms: 0,
            fingerprint: String::new(),
            status: "waiting".into(),
            error: None,
            output_path: None,
            output_bytes: None,
            output_bit_depth: None,
            outcome: None,
            elapsed_ms: None,
        }
    }
    #[test]
    fn stop_resume_preserves_settings_and_does_not_repeat_success() {
        let mut q = Queue::new(Settings::default());
        q.import(vec![task("a"), task("b"), task("a")]);
        assert_eq!(q.tasks.len(), 2);
        let original = Settings {
            target: Some(85.0),
            ..Default::default()
        };
        q.start(original.clone()).unwrap();
        assert!(q.start(Settings::default()).is_err());
        let (mut first, _) = q.next().unwrap();
        q.stopping = true;
        first.status = "completed".into();
        q.finish("a", Ok(first));
        assert!(q.next().is_none());
        assert!(!q.running);
        assert_eq!(q.tasks[1].status, "waiting");
        q.start(Settings {
            target: Some(95.0),
            ..Default::default()
        })
        .unwrap();
        let (second, settings) = q.next().unwrap();
        assert_eq!(second.id, "b");
        assert_eq!(settings, original);
    }
    #[test]
    fn failure_continues_and_retry_only_requeues_failed() {
        let mut q = Queue::new(Settings::default());
        q.import(vec![task("a"), task("b")]);
        q.start(Settings::default()).unwrap();
        q.next().unwrap();
        assert!(q.retry().is_err());
        q.finish("a", Err("bad input".into()));
        let (mut second, _) = q.next().unwrap();
        second.status = "completed".into();
        q.finish("b", Ok(second));
        assert!(q.next().is_none());
        q.retry().unwrap();
        assert_eq!(q.tasks[0].status, "waiting");
        assert_eq!(q.tasks[1].status, "completed");
    }
    #[test]
    fn reimport_replaces_changed_source_and_keeps_unchanged_completed_tasks() {
        let mut q = Queue::new(Settings::default());
        let mut original = task("a");
        original.fingerprint = "old".into();
        q.import(vec![original.clone()]);
        q.tasks[0].status = "completed".into();
        let mut report = ImportReport::default();
        q.import_report(vec![original.clone()], &mut report);
        assert_eq!(report.duplicates, 1);
        assert_eq!(q.tasks[0].status, "completed");
        original.fingerprint = "new same size and timestamp".into();
        q.import_report(vec![original], &mut report);
        assert_eq!(report.updated, 1);
        assert_eq!(q.tasks[0].status, "waiting");
        assert!(q.tasks[0].output_path.is_none());
    }
}
