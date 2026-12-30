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

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueMeta {
    pub running: bool,
    pub stopping: bool,
    pub paused: bool,
    pub scanning: bool,
    pub settings: Settings,
    pub revision: u64,
}

pub fn task_memory_cost(t: &Task) -> u64 {
    let pixels = u64::from(t.width) * u64::from(t.height);
    match t.format.as_deref() {
        Some("jpeg" | "webp") => 32 * 1024 * 1024 + 24 * pixels + 4 * t.bytes,
        _ => 64 * 1024 * 1024 + 64 * pixels + 4 * t.bytes,
    }
}

pub fn is_png_task(t: &Task) -> bool {
    t.format.as_deref().unwrap_or("png") == "png"
}

pub fn queue_budget(available: u64) -> u64 {
    // Reserve three quarters of available RAM for the OS, previews and
    // codec overhead.
    (available / 4).min(768 * 1024 * 1024)
}

pub enum ClaimOutcome {
    Task {
        index: usize,
        task: Task,
        settings: Settings,
        is_png: bool,
        cost: u64,
    },
    Wait,
    Done,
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
    pub active_tasks: usize,
    pub active_png: usize,
    pub in_flight_bytes: u64,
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
            active_tasks: 0,
            active_png: 0,
            in_flight_bytes: 0,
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
    pub fn meta(&self) -> QueueMeta {
        QueueMeta {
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
        self.active_tasks = 0;
        self.active_png = 0;
        self.in_flight_bytes = 0;
        self.paused = false;
        self.running = true;
        self.stopping = false;
        Ok(())
    }
    pub fn waiting_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.status == "waiting").count()
    }
    pub fn peek(&self) -> Option<usize> {
        (self.cursor..self.tasks.len()).find(|&i| self.tasks[i].status == "waiting")
    }
    /// Continuously claims one eligible task without a batch barrier, respecting
    /// total worker slots, per-format PNG concurrency limits (to avoid Rayon
    /// oversubscription), and live in-flight memory accounting.
    pub fn claim_one(
        &mut self,
        max_workers: usize,
        max_png: usize,
        available: u64,
    ) -> ClaimOutcome {
        if !self.running {
            return ClaimOutcome::Done;
        }
        if self.stopping {
            if self.active_tasks == 0 {
                self.paused = false;
                self.running = false;
                self.stopping = false;
                return ClaimOutcome::Done;
            }
            return ClaimOutcome::Wait;
        }
        let Some(first) = self.peek() else {
            if self.active_tasks == 0 {
                self.paused = false;
                self.running = false;
                return ClaimOutcome::Done;
            }
            return ClaimOutcome::Wait;
        };
        self.cursor = first;
        if self.paused || self.active_tasks >= max_workers {
            return ClaimOutcome::Wait;
        }
        let budget = queue_budget(available);
        let remaining = budget.saturating_sub(self.in_flight_bytes);
        let selected = if self.active_tasks == 0 {
            // Admit at least one bounded image when idle to avoid starvation.
            Some(first)
        } else {
            let head = &self.tasks[first];
            let head_png = is_png_task(head);
            let head_cost = task_memory_cost(head);
            if (!head_png || self.active_png < max_png) && head_cost <= remaining {
                Some(first)
            } else if head_png && self.active_png >= max_png {
                // PNG slots are saturated (pngdeer uses internal Rayon parallelism),
                // so let idle workers process waiting JPEG/WebP tasks in parallel.
                (first + 1..self.tasks.len()).find(|&idx| {
                    let t = &self.tasks[idx];
                    t.status == "waiting" && !is_png_task(t) && task_memory_cost(t) <= remaining
                })
            } else {
                None
            }
        };
        let Some(index) = selected else {
            return ClaimOutcome::Wait;
        };
        let is_png = is_png_task(&self.tasks[index]);
        let cost = task_memory_cost(&self.tasks[index]);
        let task = &mut self.tasks[index];
        task.status = "processing".into();
        task.error = None;
        let task_clone = task.clone();
        let settings = self
            .frozen
            .get(&task_clone.id)
            .cloned()
            .unwrap_or_else(|| self.settings.clone());
        self.active_tasks += 1;
        if is_png {
            self.active_png += 1;
        }
        self.in_flight_bytes = self.in_flight_bytes.saturating_add(cost);
        if index == self.cursor {
            self.cursor = index + 1;
        }
        ClaimOutcome::Task {
            index,
            task: task_clone,
            settings,
            is_png,
            cost,
        }
    }
    /// Records task completion, releases its live memory/format slot, and
    /// transitions the queue to idle if this was the final active task.
    pub fn finish_and_release(
        &mut self,
        i: usize,
        is_png: bool,
        cost: u64,
        result: Result<Task, String>,
    ) -> bool {
        self.finish_at(i, result);
        self.active_tasks = self.active_tasks.saturating_sub(1);
        if is_png {
            self.active_png = self.active_png.saturating_sub(1);
        }
        self.in_flight_bytes = self.in_flight_bytes.saturating_sub(cost);
        if self.active_tasks == 0 && (self.stopping || self.peek().is_none()) {
            self.paused = false;
            self.running = false;
            self.stopping = false;
            return true;
        }
        false
    }
    #[cfg(test)]
    pub fn claim(&mut self, slots: usize, available: u64) -> Vec<(usize, Task, Settings)> {
        let mut batch = Vec::new();
        let mut budget = queue_budget(available);
        if self.stopping || self.peek().is_none() {
            self.next();
            return batch;
        }
        if self.paused {
            return batch;
        }
        while batch.len() < slots {
            let Some(i) = self.peek() else { break };
            let cost = task_memory_cost(&self.tasks[i]);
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
    #[cfg(test)]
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

    #[test]
    fn streaming_claim_backfills_immediately_and_caps_png_concurrency() {
        let mut q = Queue::new(Settings::default());
        let mut jpg1 = task("j1");
        jpg1.format = Some("jpeg".into());
        let mut webp1 = task("w1");
        webp1.format = Some("webp".into());
        q.import(vec![task("p1"), task("p2"), task("p3"), jpg1, webp1]);
        q.start(Settings::default()).unwrap();

        // max_workers=4, max_png=2: claims p1, p2, then skips p3 to backfill j1 and w1!
        let c1 = q.claim_one(4, 2, u64::MAX);
        let ClaimOutcome::Task {
            index: i1,
            task: t1,
            is_png: ip1,
            cost: cost1,
            ..
        } = c1
        else {
            panic!("expected p1");
        };
        assert_eq!(t1.id, "p1");
        assert!(ip1);

        let ClaimOutcome::Task {
            index: i2,
            task: t2,
            is_png: ip2,
            cost: cost2,
            ..
        } = q.claim_one(4, 2, u64::MAX)
        else {
            panic!("expected p2");
        };
        assert_eq!(t2.id, "p2");
        assert!(ip2);

        let ClaimOutcome::Task {
            index: i3,
            task: t3,
            is_png: ip3,
            cost: cost3,
            ..
        } = q.claim_one(4, 2, u64::MAX)
        else {
            panic!("expected j1 backfill while PNG slots full");
        };
        assert_eq!(t3.id, "j1");
        assert!(!ip3);

        let ClaimOutcome::Task {
            index: i4,
            task: t4,
            is_png: ip4,
            cost: cost4,
            ..
        } = q.claim_one(4, 2, u64::MAX)
        else {
            panic!("expected w1 backfill");
        };
        assert_eq!(t4.id, "w1");
        assert!(!ip4);

        // All 4 worker slots are full now.
        assert!(matches!(q.claim_one(4, 2, u64::MAX), ClaimOutcome::Wait));

        // Finishing j1 frees a worker slot, but PNG slots are still 2/2 so p3 must wait.
        assert!(!q.finish_and_release(i3, ip3, cost3, Ok(t3)));
        assert!(matches!(q.claim_one(4, 2, u64::MAX), ClaimOutcome::Wait));

        // Finishing p1 immediately unlocks p3 without waiting for p2 or w1 (no batch barrier!).
        assert!(!q.finish_and_release(i1, ip1, cost1, Ok(t1)));
        let ClaimOutcome::Task {
            index: i5,
            task: t5,
            is_png: ip5,
            cost: cost5,
            ..
        } = q.claim_one(4, 2, u64::MAX)
        else {
            panic!("expected p3 once a PNG slot freed");
        };
        assert_eq!(t5.id, "p3");
        assert!(ip5);

        // Finish remaining tasks; only the very last finish transitions queue to idle.
        assert!(!q.finish_and_release(i2, ip2, cost2, Ok(t2)));
        assert!(!q.finish_and_release(i4, ip4, cost4, Ok(t4)));
        assert!(q.finish_and_release(i5, ip5, cost5, Ok(t5)));
        assert!(!q.running);
        assert_eq!(q.active_tasks, 0);
        assert_eq!(q.active_png, 0);
        assert_eq!(q.in_flight_bytes, 0);
    }

    #[test]
    fn streaming_claim_respects_pause_stop_and_live_memory_release() {
        let mut q = Queue::new(Settings::default());
        let mut big = task("big");
        big.width = 5000;
        big.height = 4000;
        q.import(vec![task("a"), big, task("c")]);
        q.start(Settings::default()).unwrap();

        let ClaimOutcome::Task {
            index: i1,
            task: t1,
            is_png: ip1,
            cost: cost1,
            ..
        } = q.claim_one(4, 2, u64::MAX)
        else {
            panic!("expected a");
        };
        // big exceeds remaining budget while a is in flight
        assert!(matches!(q.claim_one(4, 2, u64::MAX), ClaimOutcome::Wait));

        // Once a completes, big is admitted immediately as the lone active task.
        assert!(!q.finish_and_release(i1, ip1, cost1, Ok(t1)));
        let ClaimOutcome::Task {
            index: i2,
            task: t2,
            is_png: ip2,
            cost: cost2,
            ..
        } = q.claim_one(4, 2, u64::MAX)
        else {
            panic!("expected big after a released memory");
        };
        assert_eq!(t2.id, "big");

        // Pausing + stopping while big is active waits until big completes, then terminates cleanly.
        q.paused = true;
        q.stopping = true;
        assert!(matches!(q.claim_one(4, 2, u64::MAX), ClaimOutcome::Wait));
        assert!(q.finish_and_release(i2, ip2, cost2, Ok(t2)));
        assert!(!q.running);
        assert!(!q.paused);
        assert!(!q.stopping);
        assert_eq!(q.tasks[2].status, "waiting");
    }

    #[test]
    fn meta_reflects_state_and_revision() {
        let mut q = Queue::new(Settings::default());
        q.import(vec![task("a")]);
        q.scanning = true;
        q.revision += 1;
        let meta = q.meta();
        assert_eq!(meta.revision, q.revision);
        assert!(meta.scanning);
        assert!(!meta.running);
        assert!(!meta.paused);
        assert!(!meta.stopping);
        assert_eq!(meta.settings.suffix, q.settings.suffix);

        q.scanning = false;
        q.start(Settings::default()).unwrap();
        q.paused = true;
        q.revision += 1;
        let meta2 = q.meta();
        assert!(meta2.revision > meta.revision);
        assert!(!meta2.scanning);
        assert!(meta2.running);
        assert!(meta2.paused);
    }
}
