use pngdeer_desktop_core::{ImportReport, Settings, Task};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub tasks: Vec<Task>,
    pub running: bool,
    pub stopping: bool,
    pub paused: bool,
    pub scanning: bool,
    pub settings: Settings,
    pub revision: u64,
}

pub struct Queue {
    pub tasks: Vec<Task>,
    pub running: bool,
    pub stopping: bool,
    pub paused: bool,
    pub scanning: bool,
    pub settings: Settings,
    pub revision: u64,
    cursor: usize,
    pub(super) frozen: HashMap<String, Settings>,
}

impl Queue {
    pub fn new(settings: Settings) -> Self {
        Self {
            tasks: Vec::new(),
            running: false,
            stopping: false,
            paused: false,
            cursor: 0,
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
            paused: self.paused,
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
        let mut positions: HashMap<_, _> = self
            .tasks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id.clone(), i))
            .collect();
        for task in tasks {
            if let Some(index) = positions.get(&task.id).copied() {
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
                positions.insert(task.id.clone(), self.tasks.len());
                self.tasks.push(task);
                report.added += 1;
            }
        }
    }
    pub fn overwrite_count(&self, settings: &Settings) -> Result<usize, String> {
        let mut count = 0;
        let mut checked = std::collections::HashSet::new();
        if settings.output_mode.as_deref() == Some("directory") {
            pngdeer_desktop_core::validate_output_directory(
                &self.tasks,
                settings.output_dir.as_deref().ok_or("请选择输出目录")?,
            )?;
        }
        for task in self.tasks.iter().filter(|t| t.status == "waiting") {
            let effective = self.frozen.get(&task.id).unwrap_or(settings);
            if effective.output_mode.as_deref() == Some("directory")
                && checked.insert(effective.output_dir.as_deref())
            {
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
        self.cursor = 0;
        self.paused = false;
        self.running = true;
        self.stopping = false;
        Ok(())
    }
    pub fn peek(&self) -> Option<usize> {
        (self.cursor..self.tasks.len()).find(|&i| self.tasks[i].status == "waiting")
    }
    pub fn claim(&mut self, slots: usize, available: u64) -> Vec<(usize, Task, Settings)> {
        let mut batch = Vec::new();
        // Reserve three quarters of available RAM for the OS, previews and
        // codec overhead. Admit at least one bounded image to avoid starvation.
        let mut budget = (available / 4).min(768 * 1024 * 1024);
        if self.stopping || self.peek().is_none() {
            self.next();
            return batch;
        }
        if self.paused {
            return batch;
        }
        while batch.len() < slots {
            let Some(i) = self.peek() else { break };
            let t = &self.tasks[i];
            let cost =
                64 * 1024 * 1024 + 64 * u64::from(t.width) * u64::from(t.height) + 4 * t.bytes;
            if !batch.is_empty() && cost > budget {
                break;
            }
            let Some((task, s)) = self.next() else { break };
            batch.push((i, task, s));
            budget = budget.saturating_sub(cost);
            if budget == 0 {
                break;
            }
        }
        batch
    }
    pub fn next(&mut self) -> Option<(Task, Settings)> {
        if !self.running {
            return None;
        }
        if self.stopping {
            self.paused = false;
            self.running = false;
            self.stopping = false;
            return None;
        }
        if let Some(i) = self.peek() {
            self.cursor = i + 1;
            let task = &mut self.tasks[i];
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
        self.paused = false;
        self.running = false;
        None
    }
    #[cfg(test)]
    pub fn finish(&mut self, id: &str, result: Result<Task, String>) {
        let i = self.tasks.iter().position(|t| t.id == id).unwrap();
        self.finish_at(i, result);
    }
    pub fn finish_at(&mut self, i: usize, result: Result<Task, String>) {
        if let Some(task) = self.tasks.get_mut(i) {
            match result {
                Ok(done) => *task = done,
                Err(error) => {
                    task.status = "failed".into();
                    task.error = Some(error);
                }
            }
        }
    }
    pub fn retry(&mut self, reason: Option<&str>) -> Result<(), String> {
        if self.running || self.scanning {
            return Err("请等待当前任务结束".into());
        }
        for task in &mut self.tasks {
            if task.status == "failed" && (reason.is_none() || reason == task.error.as_deref()) {
                self.frozen.remove(&task.id);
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
            strategy: None,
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
        assert!(q.retry(None).is_err());
        q.finish("a", Err("bad input".into()));
        let (mut second, _) = q.next().unwrap();
        second.status = "completed".into();
        q.finish("b", Ok(second));
        assert!(q.next().is_none());
        q.retry(Some("different")).unwrap();
        assert_eq!(q.tasks[0].status, "failed");
        q.retry(Some("bad input")).unwrap();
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

    #[test]
    fn reduced_memory_limits_parallel_admission() {
        let mut q = Queue::new(Settings::default());
        q.import(vec![task("a"), task("b")]);
        q.start(Settings::default()).unwrap();
        assert_eq!(q.claim(4, 256 * 1024 * 1024).len(), 1);
    }
    #[test]
    fn claims_respect_pause_memory_and_stop() {
        let mut q = Queue::new(Settings::default());
        let mut big = task("b");
        big.width = 5000;
        big.height = 4000;
        q.import(vec![task("a"), big, task("c"), task("d"), task("e")]);
        q.start(Settings::default()).unwrap();
        q.paused = true;
        assert!(q.claim(4, u64::MAX).is_empty());
        assert!(q.running);
        q.paused = false;
        assert_eq!(q.claim(4, u64::MAX).len(), 1);
        q.finish("a", Err("failed".into()));
        assert_eq!(q.claim(4, u64::MAX).len(), 1);
        q.finish("b", Err("failed".into()));
        assert_eq!(q.claim(2, u64::MAX).len(), 2);
        q.finish("d", Err("failed".into()));
        q.finish("c", Err("failed".into()));
        q.paused = true;
        q.stopping = true;
        assert!(q.claim(2, u64::MAX).is_empty());
        assert!(!q.running);
        assert_eq!(q.tasks[4].status, "waiting");
    }
}
