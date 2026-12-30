//! Native multi-format desktop adapter. Source replacement requires explicit per-run consent.
use serde::{Deserialize, Serialize};
pub mod formats;
mod strategy;
#[derive(Default, Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Smart,
    Custom,
    Lossless,
    Small,
}

use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::{Instant, UNIX_EPOCH},
};

/// Conservative initial limits; large-image performance certification remains a release task.
pub const MAX_PIXELS: u64 = 20_000_000;
pub const MAX_INPUT_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct JpegSettings {
    pub quality: u8,
}
impl Default for JpegSettings {
    fn default() -> Self {
        Self { quality: 85 }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct WebpSettings {
    pub mode: String,
    pub quality: u8,
}
impl Default for WebpSettings {
    fn default() -> Self {
        Self {
            mode: "preserve".into(),
            quality: 80,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub mode: Mode,
    pub backup: bool,
    pub speed: String,
    pub size_kb: Option<u32>,
    pub jpeg: JpegSettings,
    pub webp: WebpSettings,
    pub target: Option<f64>,
    pub fine_search: bool,
    pub recursive: bool,
    pub allow_16_bit: bool,
    pub output_dir: Option<String>,
    pub output_mode: Option<String>,
    pub preserve_structure: bool,
    pub suffix: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: Mode::Smart,
            backup: false,
            speed: "smart".into(),
            size_kb: None,
            jpeg: JpegSettings::default(),
            webp: WebpSettings::default(),
            target: None,
            fine_search: false,
            recursive: true,
            allow_16_bit: false,
            output_dir: None,
            output_mode: None,
            preserve_structure: true,
            suffix: "_compressed".into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub format: Option<String>,
    pub display_width: u32,
    pub display_height: u32,
    pub has_alpha: bool,
    pub webp_encoding: Option<String>,
    #[serde(default)]
    pub fingerprint: String,
    pub id: String,
    pub path: String,
    pub name: String,
    pub source_root: Option<String>,
    pub relative_path: Option<String>,
    pub bytes: u64,
    pub width: u32,
    pub height: u32,
    pub bit_depth: u8,
    pub modified_ms: u64,
    pub status: String,
    pub error: Option<String>,
    pub output_path: Option<String>,
    #[serde(default)]
    pub output_bit_depth: Option<u8>,
    pub output_bytes: Option<u64>,
    #[serde(default)]
    pub strategy: Option<String>,
    pub outcome: Option<String>,
    pub elapsed_ms: Option<u64>,
}

pub fn validate_settings(s: &Settings) -> Result<(), String> {
    if !matches!(s.speed.as_str(), "smart" | "fast" | "fine" | "lossless")
        || matches!(s.size_kb, Some(0 | 131073..))
    {
        return Err("压缩模式或目标大小无效".into());
    }
    match s.output_mode.as_deref() {
        Some("directory") if s.output_dir.is_none() || !s.suffix.is_empty() => {
            return Err("指定目录模式需要选择目录且不使用后缀".into())
        }
        Some("overwrite") if s.output_dir.is_some() || !s.suffix.is_empty() => {
            return Err("覆盖模式不能设置其他目录或后缀".into())
        }
        Some("suffix") if s.output_dir.is_some() || s.suffix.trim().is_empty() => {
            return Err("原目录另存模式必须填写后缀".into())
        }
        Some("directory" | "overwrite" | "suffix") | None => {}
        _ => return Err("保存方式无效".into()),
    }
    if s.jpeg.quality == 0 || s.jpeg.quality > 100 || s.webp.quality > 100 {
        return Err("JPEG 质量须为 1–100，WebP 质量须为 0–100".into());
    }
    if !["preserve", "lossless", "lossy"].contains(&s.webp.mode.as_str()) {
        return Err("WebP 压缩模式无效".into());
    }
    if s.target
        .is_some_and(|v| !v.is_finite() || !(0.0..=100.0).contains(&v))
    {
        return Err("质量目标须为 0–100 的有限数值".into());
    }
    if s.suffix.len() > 64
        || s.suffix
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        || s.suffix.ends_with(' ')
        || s.suffix.ends_with('.')
    {
        return Err("文件后缀不能包含路径/非法字符或以空格、点结尾，最长 64 字节".into());
    }
    if s.output_dir
        .as_ref()
        .is_some_and(|p| p.trim().is_empty() || !Path::new(p).is_absolute())
    {
        return Err("输出目录必须为绝对路径".into());
    }
    Ok(())
}
fn stamp(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |v| v.as_millis() as u64)
}
fn read_limited(path: &Path) -> Result<Vec<u8>, String> {
    let f = fs::File::open(path).map_err(|e| format!("无法读取文件：{e}"))?;
    if f.metadata().map_err(|e| e.to_string())?.len() > MAX_INPUT_BYTES {
        return Err("文件超过 128 MiB 安全限制".into());
    }
    let mut data = Vec::new();
    f.take(MAX_INPUT_BYTES + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() as u64 > MAX_INPUT_BYTES {
        return Err("读取期间文件超过安全限制".into());
    }
    Ok(data)
}
#[derive(Debug)]
struct Header {
    width: u32,
    height: u32,
    depth: u8,
    has_alpha: bool,
    animated: bool,
}
fn inspect(data: &[u8]) -> Result<Header, String> {
    if data.get(..8) != Some(b"\x89PNG\r\n\x1a\n") {
        return Err("不是有效 PNG 文件".into());
    }
    let mut cursor = 8usize;
    let mut header = None;
    let mut idat = false;
    let mut ended = false;
    let mut animated = false;
    let mut has_alpha = false;
    while cursor < data.len() {
        let head = data
            .get(cursor..cursor.checked_add(8).ok_or("PNG 长度溢出")?)
            .ok_or("PNG 信息块截断")?;
        let len = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
        let end = cursor
            .checked_add(12)
            .and_then(|n| n.checked_add(len))
            .ok_or("PNG 长度溢出")?;
        let chunk = data.get(cursor..end).ok_or("PNG 信息块截断")?;
        let kind = &head[4..8];
        let body = &chunk[8..8 + len];
        let crc = u32::from_be_bytes(chunk[8 + len..].try_into().unwrap());
        if crc32fast::hash(&chunk[4..8 + len]) != crc {
            return Err("PNG CRC 校验失败".into());
        }
        if header.is_none() && kind != b"IHDR" {
            return Err("PNG 缺少首个 IHDR".into());
        }
        match kind {
            b"IHDR" => {
                if header.is_some() || len != 13 {
                    return Err("PNG IHDR 无效".into());
                }
                let width = u32::from_be_bytes(body[..4].try_into().unwrap());
                let height = u32::from_be_bytes(body[4..8].try_into().unwrap());
                if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
                    return Err("图片尺寸无效或超过 2000 万像素安全限制".into());
                }
                let depth = body[8];
                let valid = match body[9] {
                    0 => [1, 2, 4, 8, 16].contains(&depth),
                    2 | 4 | 6 => [8, 16].contains(&depth),
                    3 => [1, 2, 4, 8].contains(&depth),
                    _ => false,
                };
                if !valid || body[10] != 0 || body[11] != 0 || body[12] > 1 {
                    return Err("PNG 编码参数无效".into());
                }
                has_alpha = matches!(body[9], 4 | 6);
                header = Some(Header {
                    width,
                    height,
                    depth,
                    has_alpha,
                    animated: false,
                });
            }
            b"tRNS" => has_alpha = true,
            b"acTL" | b"fcTL" | b"fdAT" => animated = true,
            b"IDAT" => idat = true,
            b"IEND" => {
                if len != 0 {
                    return Err("PNG IEND 无效".into());
                }
                ended = true;
                break;
            }
            _ => {}
        }
        cursor = end;
    }
    if !ended || !idat {
        return Err("PNG 缺少 IDAT 或 IEND".into());
    }
    let mut h = header.ok_or("PNG 缺少 IHDR")?;
    h.has_alpha = has_alpha;
    h.animated = animated;
    Ok(h)
}
fn inspect_image(data: &[u8]) -> Result<formats::FormatInfo, String> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        let h = inspect(data)?;
        Ok(formats::FormatInfo {
            format: "png",
            width: h.width,
            height: h.height,
            display_width: h.width,
            display_height: h.height,
            bit_depth: h.depth,
            has_alpha: h.has_alpha,
            animated: h.animated,
            webp_encoding: None,
            orientation: 1,
        })
    } else {
        formats::inspect(data)
    }
}

fn task_for(path: &Path, root: Option<&Path>, s: &Settings) -> Task {
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canonical.to_string_lossy().into_owned();
    let meta = fs::metadata(&canonical).ok();
    let mut task = Task {
        format: None,
        display_width: 0,
        display_height: 0,
        has_alpha: false,
        webp_encoding: None,
        fingerprint: String::new(),
        id: format!("{:x}", Sha256::digest(text.as_bytes())),
        path: text,
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        source_root: root.map(|r| r.to_string_lossy().into_owned()),
        relative_path: root
            .and_then(|r| canonical.strip_prefix(r).ok())
            .map(|p| p.to_string_lossy().into_owned()),
        bytes: meta.as_ref().map_or(0, |m| m.len()),
        modified_ms: meta.as_ref().map_or(0, stamp),
        width: 0,
        height: 0,
        bit_depth: 0,
        status: "waiting".into(),
        error: None,
        output_path: None,
        output_bytes: None,
        output_bit_depth: None,
        strategy: None,
        outcome: None,
        elapsed_ms: None,
    };
    match read_limited(&canonical).and_then(|d| {
        task.fingerprint = format!("{:x}", Sha256::digest(&d));
        inspect_image(&d)
    }) {
        Ok(h) => {
            task.width = h.width;
            task.height = h.height;
            task.bit_depth = h.bit_depth;
            task.format = Some(h.format.into());
            task.display_width = h.display_width;
            task.display_height = h.display_height;
            task.has_alpha = h.has_alpha;
            task.webp_encoding = h.webp_encoding;
            if h.animated {
                task.status = "skipped".into();
                task.error = Some("不支持 APNG 动画，已跳过以保护动画帧".into());
            } else if h.bit_depth == 16 && !s.allow_16_bit {
                task.status = "skipped".into();
                task.error = Some("16 位 PNG 已跳过；启用「允许导入 16 位 PNG」后重新导入".into());
            }
        }
        Err(e) => {
            task.status = if e.contains("不支持") || e.contains("已跳过") {
                "skipped"
            } else {
                "failed"
            }
            .into();
            task.error = Some(e);
        }
    }
    task
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub discovered: usize,
    pub added: usize,
    pub duplicates: usize,
    pub updated: usize,
    pub unsupported: usize,
    pub excluded: usize,
    pub unreadable: usize,
    pub cancelled: bool,
    pub issues: Vec<ImportIssue>,
    pub omitted_issues: usize,
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssue {
    pub path: String,
    pub code: String,
    pub message: String,
}
impl ImportReport {
    fn issue(&mut self, path: &Path, code: &str, message: impl Into<String>) {
        if self.issues.len() < 100 {
            self.issues.push(ImportIssue {
                path: path.to_string_lossy().into_owned(),
                code: code.into(),
                message: message.into(),
            });
        } else {
            self.omitted_issues += 1;
        }
    }
}
pub struct ScanResult {
    pub tasks: Vec<Task>,
    pub report: ImportReport,
}
pub fn scan(paths: &[String], settings: &Settings) -> Result<Vec<Task>, String> {
    scan_with_cancel(paths, settings, || false)
}
pub fn scan_with_cancel(
    paths: &[String],
    s: &Settings,
    cancel: impl Fn() -> bool,
) -> Result<Vec<Task>, String> {
    Ok(scan_report(paths, s, cancel)?.tasks)
}
pub fn scan_report(
    paths: &[String],
    s: &Settings,
    cancel: impl Fn() -> bool,
) -> Result<ScanResult, String> {
    validate_settings(s)?;
    let excluded = s.output_dir.as_ref().and_then(|p| fs::canonicalize(p).ok());
    let mut result = ScanResult {
        tasks: Vec::new(),
        report: ImportReport::default(),
    };
    let mut seen = HashSet::new();
    let mut candidates: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for input in paths {
        if cancel() {
            result.report.cancelled = true;
            break;
        }
        let path = PathBuf::from(input);
        if !path.is_absolute() {
            return Err("输入路径必须为绝对路径".into());
        }
        let root = if fs::symlink_metadata(&path)
            .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
        {
            Some(fs::canonicalize(&path).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let mut pending = vec![root.clone().unwrap_or(path)];
        while let Some(p) = pending.pop() {
            if cancel() {
                result.report.cancelled = true;
                break;
            }
            let meta = match fs::symlink_metadata(&p) {
                Ok(m) => m,
                Err(e) => {
                    result.report.unreadable += 1;
                    result
                        .report
                        .issue(&p, "unreadable", format!("无法读取：{e}"));
                    continue;
                }
            };
            if meta.file_type().is_symlink() {
                result.report.excluded += 1;
                result.report.issue(&p, "symlink", "符号链接已排除");
                continue;
            }
            if meta.is_dir() {
                if excluded.as_ref().is_some_and(|e| p == *e) && root.as_ref() != Some(&p) {
                    result.report.excluded += 1;
                    result.report.issue(
                        &p,
                        "output_directory",
                        "输出目录已排除；请选择其他输入目录或修改输出位置",
                    );
                    continue;
                }
                if root.as_ref().is_some_and(|r| p != *r) && !s.recursive {
                    result.report.excluded += 1;
                    result
                        .report
                        .issue(&p, "non_recursive", "未启用包含子文件夹");
                    continue;
                }
                match fs::read_dir(&p) {
                    Ok(entries) => {
                        let mut children = Vec::new();
                        for entry in entries {
                            match entry {
                                Ok(e) => children.push(e.path()),
                                Err(e) => {
                                    result.report.unreadable += 1;
                                    result.report.issue(
                                        &p,
                                        "unreadable",
                                        format!("目录条目无法读取：{e}"),
                                    );
                                }
                            }
                        }
                        children.sort();
                        pending.extend(children.into_iter().rev());
                    }
                    Err(e) => {
                        result.report.unreadable += 1;
                        result
                            .report
                            .issue(&p, "unreadable", format!("无法扫描目录：{e}"));
                    }
                }
            } else if meta.is_file() {
                let supported = p.extension().is_some_and(|e| {
                    ["png", "jpg", "jpeg", "webp"]
                        .iter()
                        .any(|ext| e.eq_ignore_ascii_case(ext))
                });
                if !supported && root.is_some() {
                    result.report.unsupported += 1;
                    continue;
                }
                candidates.push((p, root.clone()));
            }
        }
    }
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get().clamp(1, 8))
        .min(candidates.len().max(1));
    let chunk_size = (workers * 4).max(1);
    for chunk in candidates.chunks(chunk_size) {
        if cancel() {
            result.report.cancelled = true;
            break;
        }
        let batch_tasks: Vec<Task> = if workers == 1 || chunk.len() <= 2 {
            chunk
                .iter()
                .map(|(p, root)| task_for(p, root.as_deref(), s))
                .collect()
        } else {
            let next_idx = std::sync::atomic::AtomicUsize::new(0);
            let slots: Vec<std::sync::Mutex<Option<Task>>> = (0..chunk.len())
                .map(|_| std::sync::Mutex::new(None))
                .collect();
            let active_workers = workers.min(chunk.len());
            std::thread::scope(|scope| {
                for _ in 0..active_workers {
                    let (next_idx, slots) = (&next_idx, &slots);
                    scope.spawn(move || loop {
                        let i = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if i >= chunk.len() {
                            break;
                        }
                        let (ref p, ref root) = chunk[i];
                        let task = task_for(p, root.as_deref(), s);
                        *slots[i]
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(task);
                    });
                }
            });
            slots
                .into_iter()
                .map(|slot| slot.into_inner().unwrap().unwrap())
                .collect()
        };
        for ((p, _), task) in chunk.iter().zip(batch_tasks) {
            if !seen.insert(task.id.clone()) {
                result.report.duplicates += 1;
                continue;
            }
            result.report.discovered += 1;
            if task.status == "skipped" {
                result.report.unsupported += 1;
                result
                    .report
                    .issue(p, "unsupported", task.error.clone().unwrap_or_default());
            }
            if task.status == "failed" {
                if task
                    .error
                    .as_deref()
                    .is_some_and(|e| e.starts_with("无法读取文件"))
                {
                    result.report.unreadable += 1;
                }
                result
                    .report
                    .issue(p, "invalid", task.error.clone().unwrap_or_default());
            }
            result.tasks.push(task);
        }
    }
    if s.output_mode.as_deref() == Some("directory") {
        validate_output_directory(
            &result.tasks,
            s.output_dir.as_deref().ok_or("请选择输出目录")?,
        )?;
    }
    Ok(result)
}

fn output_parent(task: &Task, s: &Settings) -> Result<PathBuf, String> {
    let input = Path::new(&task.path);
    let selected = if let Some(dir) = &s.output_dir {
        PathBuf::from(dir)
    } else {
        input.parent().ok_or("源文件没有父目录")?.to_path_buf()
    };
    fs::create_dir_all(&selected).map_err(|e| format!("无法创建输出目录：{e}"))?;
    let base = fs::canonicalize(&selected).map_err(|e| e.to_string())?;
    let mut relative_dir = PathBuf::new();
    if s.output_dir.is_some() && s.preserve_structure {
        if let (Some(root), Some(relative)) = (&task.source_root, &task.relative_path) {
            let relative = Path::new(relative);
            if relative
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            {
                return Err("相对路径无效".into());
            }
            let root = Path::new(root);
            let name = root.file_name().unwrap_or_default().to_string_lossy();
            let hash = format!("{:x}", Sha256::digest(root.to_string_lossy().as_bytes()));
            relative_dir.push(format!("{}-{}", name, &hash[..6]));
            if let Some(p) = relative.parent() {
                relative_dir.push(p);
            }
        }
    }
    // Check before creating each child: an existing symlink must not redirect writes outside base.
    let mut parent = base.clone();
    for component in relative_dir.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err("输出相对目录无效".into());
        }
        parent.push(component);
        match fs::symlink_metadata(&parent) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err("输出子目录不得为符号链接".into())
            }
            Ok(meta) if !meta.is_dir() => return Err("输出子路径已被文件占用".into()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                match fs::create_dir(&parent) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("无法创建输出子目录：{e}")),
                }
                if fs::symlink_metadata(&parent)
                    .map_err(|e| e.to_string())?
                    .file_type()
                    .is_symlink()
                {
                    return Err("输出子目录已变化".into());
                }
            }
            Err(e) => return Err(e.to_string()),
        }
        let canonical = fs::canonicalize(&parent).map_err(|e| e.to_string())?;
        if !canonical.starts_with(&base) {
            return Err("输出子目录超出所选目录".into());
        }
        parent = canonical;
    }
    Ok(parent)
}

/// Keep ordinary names familiar while bounding exported design-layer names. Hash the full
/// original stem so different layers sharing a long prefix retain distinct output names.
#[cfg(test)]
fn output_filename(stem: &str, suffix: &str, sequence: u32) -> String {
    output_filename_for(stem, suffix, sequence, "png")
}
fn output_filename_for(stem: &str, suffix: &str, sequence: u32, extension: &str) -> String {
    let base = stem.strip_suffix(suffix).unwrap_or(stem);
    let number = if sequence == 0 {
        String::new()
    } else {
        format!("_{sequence}")
    };
    let projected_bytes = base.len() + suffix.len() + number.len() + extension.len() + 1;
    let base = if stem.chars().count() > 64 || projected_bytes > 200 {
        let mut prefix = String::new();
        for c in base.chars().take(32) {
            if prefix.len() + c.len_utf8() > 96 {
                break;
            }
            prefix.push(c);
        }
        let hash = format!("{:x}", Sha256::digest(stem.as_bytes()));
        format!("{prefix}_{}", &hash[..8])
    } else {
        base.to_string()
    };
    format!("{base}{suffix}{number}.{extension}")
}

/// Disallow every queued source directory, including aliases and imported folder roots.
pub fn validate_output_directory(tasks: &[Task], directory: &str) -> Result<(), String> {
    let destination = fs::canonicalize(directory).map_err(|e| format!("无法访问输出目录：{e}"))?;
    if !destination.is_dir() {
        return Err("请选择文件夹作为输出目录".into());
    }
    let mut checked_parents: HashSet<&Path> = HashSet::new();
    let mut checked_roots: HashSet<&str> = HashSet::new();
    for task in tasks {
        let source = Path::new(&task.path).parent().ok_or("源目录无效")?;
        if checked_parents.insert(source) {
            let resolved = fs::canonicalize(source).map_err(|e| format!("无法验证源目录：{e}"))?;
            if resolved == destination {
                return Err(format!("输出目录不能是任意图片的源目录：{}。请选择其他目录，或使用直接覆盖原图 / 原目录增加后缀。", destination.display()));
            }
        }
        if let Some(root) = task.source_root.as_deref() {
            if checked_roots.insert(root)
                && fs::canonicalize(root).is_ok_and(|resolved| resolved == destination)
            {
                return Err(format!("输出目录不能是任意图片的源目录：{}。请选择其他目录，或使用直接覆盖原图 / 原目录增加后缀。", destination.display()));
            }
        }
    }
    Ok(())
}

/// Resolve directories rather than comparing user-entered path strings.
pub fn replaces_source(task: &Task, s: &Settings) -> Result<bool, String> {
    if !s.suffix.is_empty() {
        return Ok(false);
    }
    let source = fs::canonicalize(&task.path).map_err(|e| e.to_string())?;
    Ok(source.parent() == Some(output_parent(task, s)?.as_path()))
}

#[derive(Default)]
pub struct OutputIndex(
    std::sync::Mutex<std::collections::HashMap<PathBuf, std::collections::HashSet<String>>>,
);

#[cfg(test)]
fn write_output(
    task: &Task,
    s: &Settings,
    data: &[u8],
    allow_replace: bool,
) -> Result<PathBuf, String> {
    write_indexed(task, s, data, allow_replace, &OutputIndex::default())
}
fn write_indexed(
    task: &Task,
    s: &Settings,
    data: &[u8],
    allow_replace: bool,
    index: &OutputIndex,
) -> Result<PathBuf, String> {
    let parent = output_parent(task, s)?;
    let stem = Path::new(&task.path)
        .file_stem()
        .ok_or("文件名无效")?
        .to_string_lossy();
    let mut temp = tempfile::Builder::new()
        .prefix(".pngdeer-")
        .suffix(".tmp")
        .tempfile_in(&parent)
        .map_err(|e| format!("无法创建临时文件：{e}"))?;
    temp.write_all(data)
        .and_then(|_| temp.as_file_mut().sync_all())
        .map_err(|e| format!("输出写入失败：{e}"))?;
    if replaces_source(task, s)? {
        if !allow_replace {
            return Err("覆盖原图需要本次确认".into());
        }
        let source = Path::new(&task.path);
        let metadata = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
        if !metadata.is_file()
            || metadata.file_type().is_symlink()
            || metadata.len() != task.bytes
            || stamp(&metadata) != task.modified_ms
        {
            return Err("写入前源文件已变化，请重新导入".into());
        }
        let original = read_limited(source)?;
        if format!("{:x}", Sha256::digest(&original)) != task.fingerprint {
            return Err("写入前源文件已变化，请重新导入".into());
        }
        if s.backup {
            let mut copy = tempfile::Builder::new()
                .prefix("pngdeer-")
                .suffix(".bak")
                .tempfile_in(&parent)
                .map_err(|e| e.to_string())?;
            copy.write_all(&original)
                .and_then(|_| copy.as_file().sync_all())
                .map_err(|e| format!("备份失败：{e}"))?;
            let mut name = source.as_os_str().to_owned();
            name.push(".bak");
            copy.persist_noclobber(PathBuf::from(name))
                .map_err(|e| format!("无法创建 .bak 备份，请检查已有备份：{}", e.error))?;
            drop(original);
            let current = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
            if !current.is_file()
                || stamp(&current) != task.modified_ms
                || format!("{:x}", Sha256::digest(read_limited(source)?)) != task.fingerprint
            {
                return Err("备份时原图已变化".into());
            }
        } else {
            drop(original);
        }
        temp.as_file()
            .set_permissions(metadata.permissions())
            .map_err(|e| e.to_string())?;
        // Publish only the fully written, validated image. Never delete the source first.
        temp.persist(source)
            .map_err(|e| format!("无法替换原图：{}", e.error))?;
        return Ok(source.to_path_buf());
    }
    let mut dirs = index.0.lock().map_err(|_| "目录索引不可用")?;
    let names = match dirs.entry(parent.clone()) {
        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
        std::collections::hash_map::Entry::Vacant(e) => e.insert(
            fs::read_dir(&parent)
                .map_err(|e| e.to_string())?
                .map(|v| v.map(|f| f.file_name().to_string_lossy().to_lowercase()))
                .collect::<std::io::Result<_>>()
                .map_err(|e| e.to_string())?,
        ),
    };
    for n in 0..10_000 {
        let extension = match task.format.as_deref() {
            Some("jpeg")
                if Path::new(&task.path)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("jpeg")) =>
            {
                "jpeg"
            }
            Some("jpeg") => "jpg",
            Some("webp") => "webp",
            _ => "png",
        };
        let filename = if s.suffix.is_empty() && n == 0 {
            Path::new(&task.path)
                .file_name()
                .ok_or("文件名无效")?
                .to_string_lossy()
                .into_owned()
        } else {
            output_filename_for(&stem, &s.suffix, n, extension)
        };
        let candidate = parent.join(&filename);
        // Explicit cross-platform case-insensitive conflict handling, in addition to atomic no-clobber.
        let key = filename.to_lowercase();
        if names.contains(&key) {
            continue;
        }
        if candidate == Path::new(&task.path) {
            return Err("输出不得覆盖原图".into());
        }
        match temp.persist_noclobber(&candidate) {
            Ok(_) => {
                names.insert(key);
                return Ok(candidate);
            }
            Err(e) => {
                if e.error.kind() == std::io::ErrorKind::AlreadyExists {
                    temp = e.file;
                    continue;
                }
                return Err(format!("无法发布输出文件：{}", e.error));
            }
        }
    }
    Err("同名输出过多，无法生成唯一文件名".into())
}

pub fn process(task: &Task, s: &Settings) -> Result<Task, String> {
    process_with_overwrite(task, s, false)
}

pub fn process_with_overwrite(
    task: &Task,
    s: &Settings,
    allow_replace: bool,
) -> Result<Task, String> {
    process_indexed(task, s, allow_replace, &OutputIndex::default())
}
pub fn process_indexed(
    task: &Task,
    s: &Settings,
    allow_replace: bool,
    index: &OutputIndex,
) -> Result<Task, String> {
    validate_settings(s)?;
    if replaces_source(task, s)? && !allow_replace {
        return Err("覆盖原图需要本次确认".into());
    }
    if s.output_mode.as_deref() == Some("directory") {
        validate_output_directory(
            std::slice::from_ref(task),
            s.output_dir.as_deref().ok_or("请选择输出目录")?,
        )?;
    }
    let start = Instant::now();
    let path = Path::new(&task.path);
    let meta = fs::symlink_metadata(path).map_err(|e| format!("无法读取源文件：{e}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("源文件已变化，请重新导入".into());
    }
    if meta.len() != task.bytes || stamp(&meta) != task.modified_ms {
        return Err("源文件已变化，请重新导入".into());
    }
    let data = read_limited(path)?;
    if task.fingerprint.is_empty() || format!("{:x}", Sha256::digest(&data)) != task.fingerprint {
        return Err("源文件内容已变化，请重新导入".into());
    }
    let (header, parsed_raster) = if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        (inspect_image(&data)?, None)
    } else {
        let parsed = formats::parse_image(&data)?;
        let info = parsed.info.clone();
        (info, Some(parsed))
    };
    if task.format.as_deref() != Some(header.format) {
        return Err("源格式已变化，请重新导入".into());
    }
    if header.animated {
        return Err("不支持动画图片".into());
    }
    if header.bit_depth == 16 && !s.allow_16_bit {
        return Err("16 位 PNG 需要明确允许降位".into());
    }
    let meta_after = fs::metadata(path).map_err(|e| e.to_string())?;
    if meta_after.len() != task.bytes || stamp(&meta_after) != task.modified_ms {
        return Err("读取期间源文件已变化，请重新导入".into());
    }
    let limit = s.size_kb.map(|v| v as usize * 1024).unwrap_or(usize::MAX);
    let mut effective = s.clone();
    let s = &mut effective;
    let png = header.format == "png";
    let raster = if png {
        None
    } else {
        Some(formats::decode(&data, &header)?)
    };
    let mut label = if let Some(pixels) = &raster {
        strategy::raster(
            s,
            header.format,
            header.width as usize,
            pixels,
            header.webp_encoding.as_deref() == Some("lossless"),
        )
    } else {
        if s.mode != Mode::Custom {
            s.target = None;
            s.fine_search = false;
            s.speed = "smart".into();
        }
        match s.mode {
            Mode::Lossless => {
                s.speed = "lossless".into();
                "PNG 无损"
            }
            Mode::Small => {
                s.target = Some(72.);
                "体积优先"
            }
            Mode::Smart => "智能",
            Mode::Custom => match s.speed.as_str() {
                "fast" => "极速",
                "lossless" => "PNG 无损",
                "fine" => "精细",
                _ => "自定义",
            },
        }
        .to_string()
    };
    let mut best = None;
    let mut best_webp_lossless = false;
    let mut outcome = "original".to_string();
    let mut applied = None;
    let mut attempted = None;
    let mut source_png_decoded = false;
    let lossless = png && s.speed == "lossless";
    if s.size_kb.is_some() && data.len() <= limit {
        label = "已达上限要求".into()
    } else if png && header.width.min(header.height) < 8 {
        label = "小图保留".into()
    } else if !(s.mode == Mode::Lossless && header.format == "jpeg") {
        // Reuse the same original pixels for every size attempt. Never
        // recompress an earlier lossy candidate.
        let bitmap = if png && !lossless {
            source_png_decoded = true;
            Some(pngdeer::codec::decode(&data).map_err(|e| format!("解码失败：{e}"))?)
        } else {
            None
        };
        let palette_kind = bitmap.as_ref().map(strategy::classify_png_palette);
        let lossless = lossless
            || (s.speed == "smart"
                && !s.fine_search
                && s.target.is_none()
                && s.size_kb.is_none()
                && matches!(palette_kind, Some(strategy::PaletteKind::FewOrFlat)));
        if lossless && !matches!(s.mode, Mode::Lossless) && s.speed != "lossless" {
            label = "少色无损".into()
        } else if let Some(image) = bitmap.as_ref().filter(|_| s.mode == Mode::Smart) {
            label = strategy::png_with_alpha(s, image, header.has_alpha).into();
            if s.speed != "lossless"
                && s.target.is_none()
                && matches!(palette_kind, Some(strategy::PaletteKind::BusyIndexed))
            {
                s.target = Some(66.);
                label = "索引优化".into();
            }
        } else if s.mode == Mode::Small
            && matches!(palette_kind, Some(strategy::PaletteKind::BusyIndexed))
        {
            s.target = Some(58.);
        } else if s.size_kb.is_some()
            && s.target.is_none()
            && matches!(palette_kind, Some(strategy::PaletteKind::BusyIndexed))
        {
            s.target = Some(66.);
        }
        let lossless = lossless || (png && s.speed == "lossless");
        let mut png_target = s.target;
        for step in [0u8, 10, 20, 30] {
            // Stop at the quality floor instead of repeating identical encodes.
            if step > 0 {
                let initial = match header.format {
                    "png" => png_target.unwrap_or(85.),
                    "jpeg" => s.jpeg.quality as f64,
                    _ => s.webp.quality as f64,
                };
                if initial - (step - 10) as f64 <= 50. {
                    break;
                }
            }
            let mut attempt = label.clone();
            let mut step_webp_lossless = false;
            let (candidate, kind) = if lossless {
                use pngdeer::codec;
                (
                    codec::with_chunks(
                        &codec::optimize(&data).map_err(|e| e.to_string())?,
                        &codec::color_chunks(&data),
                    ),
                    "lossless",
                )
            } else if let Some(image) = bitmap.as_ref() {
                let settings = pngdeer::Settings {
                    target: if step == 0 {
                        s.target
                    } else {
                        Some((png_target.unwrap_or(85.) - step as f64).max(50.))
                    },
                    preview_pixels: match s.speed.as_str() {
                        "fast" => 90000,
                        "fine" => 0,
                        _ if s.fine_search => 0,
                        _ => pngdeer::PREVIEW_PIXELS,
                    },
                    ..Default::default()
                };
                let r = pngdeer::compress_decoded(&data, image, &settings)
                    .map_err(|e| format!("压缩失败：{e}"))?;
                png_target.get_or_insert(r.report.target);
                if matches!(r.outcome, "lossless" | "exact") {
                    attempt = "PNG 无损".into()
                } else {
                    attempt = format!("{} {:.0}", label, r.report.target)
                }
                (r.png, r.outcome)
            } else {
                let quality = |q: u8| q.saturating_sub(step).max(q.min(50));
                if header.format == "jpeg" {
                    attempt = format!("JPEG Q{}", quality(s.jpeg.quality))
                } else if label == "WebP" {
                    attempt = format!("WebP Q{}", quality(s.webp.quality))
                }
                let parsed = parsed_raster.as_ref().ok_or("缺少图像头信息")?;
                let (encoded, is_lossless) = formats::encode_candidate(
                    parsed,
                    quality(s.jpeg.quality),
                    &s.webp.mode,
                    quality(s.webp.quality),
                    raster.as_deref().ok_or("缺少解码像素")?,
                )?;
                step_webp_lossless = is_lossless;
                (encoded, "compressed")
            };
            if candidate.len() < best.as_ref().map_or(data.len(), Vec::len) {
                best = Some(candidate);
                best_webp_lossless = step_webp_lossless;
                outcome = kind.into();
                applied = Some(attempt.clone());
            }
            attempted = Some(attempt);
            if best.as_ref().map_or(data.len(), Vec::len) <= limit
                || lossless
                || (header.format == "webp"
                    && (s.webp.mode == "lossless"
                        || (s.webp.mode == "preserve"
                            && task.webp_encoding.as_deref() == Some("lossless"))))
            {
                break;
            }
        }
    }
    let output_bytes = best.as_deref().unwrap_or(&data);
    if output_bytes.len() > limit {
        return Err("未达到目标大小，请调高体积上限或调整质量".into());
    }
    let output_header = if let Some(out) = best.as_deref() {
        if let Some(parsed) = parsed_raster.as_ref() {
            formats::verify_encoded(
                parsed,
                out,
                raster.as_deref().ok_or("缺少解码像素")?,
                best_webp_lossless,
            )?
        } else {
            let oh = inspect_image(out)?;
            let decoded = pngdeer::codec::decode(out).map_err(|e| format!("输出验证失败：{e}"))?;
            if decoded.width != header.width as usize || decoded.height != header.height as usize {
                return Err("输出尺寸与原图不一致".into());
            }
            oh
        }
    } else {
        // Output falls back to the already-validated source bytes.
        if png && !source_png_decoded {
            let decoded =
                pngdeer::codec::decode(output_bytes).map_err(|e| format!("输出验证失败：{e}"))?;
            if decoded.width != header.width as usize || decoded.height != header.height as usize {
                return Err("输出尺寸与原图不一致".into());
            }
        }
        header.clone()
    };
    drop(raster);
    if output_header.format != header.format
        || (output_header.width, output_header.height) != (header.width, header.height)
        || (output_header.display_width, output_header.display_height)
            != (header.display_width, header.display_height)
    {
        return Err("输出格式或尺寸与原图不一致".into());
    }
    let output = if outcome == "original" && replaces_source(task, s)? {
        path.to_path_buf()
    } else {
        write_indexed(task, s, output_bytes, allow_replace, index)?
    };
    let mut done = task.clone();
    done.status = "completed".into();
    done.error = None;
    done.output_path = Some(output.to_string_lossy().into_owned());
    done.output_bytes = Some(output_bytes.len() as u64);
    done.output_bit_depth = Some(output_header.bit_depth);
    done.strategy = Some(applied.or(attempted).unwrap_or(label));
    done.outcome = Some(outcome);
    done.elapsed_ms = Some(start.elapsed().as_millis() as u64);
    Ok(done)
}

fn push_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32fast::hash(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Single-pass fast PNG encoder for local IPC previews (level-1 zlib, no multi-filter search).
pub(crate) fn encode_preview_png(pixels: &[[u8; 4]], w: u32, h: u32, tag_srgb: bool) -> Vec<u8> {
    let row_bytes = w as usize * 4;
    let mut raw = Vec::with_capacity(h as usize * (row_bytes + 1));
    for row in pixels.chunks_exact(w as usize) {
        raw.push(0);
        raw.extend_from_slice(row.as_flattened());
    }
    let idat = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 1);
    drop(raw);
    let mut png = Vec::with_capacity(33 + if tag_srgb { 13 } else { 0 } + 12 + idat.len() + 12);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = [0u8; 13];
    ihdr[..4].copy_from_slice(&w.to_be_bytes());
    ihdr[4..8].copy_from_slice(&h.to_be_bytes());
    ihdr[8..].copy_from_slice(&[8, 6, 0, 0, 0]);
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    if tag_srgb {
        push_png_chunk(&mut png, b"sRGB", &[0]);
    }
    push_png_chunk(&mut png, b"IDAT", &idat);
    push_png_chunk(&mut png, b"IEND", &[]);
    png
}

/// Preview bytes are always PNG. Full-size reads remain bounded by MAX_PIXELS/MAX_INPUT_BYTES.
pub fn read_preview_original(path: &str) -> Result<Vec<u8>, String> {
    render_preview(&read_limited(Path::new(path))?, None)
}
pub fn preview(path: &str, max_side: u32) -> Result<Vec<u8>, String> {
    render_preview(&read_limited(Path::new(path))?, Some(max_side))
}
/// Authorize a frozen source identity and reject symlink substitutions before previewing.
pub fn preview_task(task: &Task, output: bool, max_side: Option<u32>) -> Result<Vec<u8>, String> {
    let path = if output {
        task.output_path.as_deref().ok_or("暂无输出文件")?
    } else {
        &task.path
    };
    let meta = fs::symlink_metadata(path).map_err(|e| format!("无法读取预览：{e}"))?;
    if !meta.is_file() || meta.file_type().is_symlink() {
        return Err("预览文件已变化，请重新导入".into());
    }
    let data = read_limited(Path::new(path))?;
    if !output
        && (task.fingerprint.is_empty()
            || format!("{:x}", Sha256::digest(&data)) != task.fingerprint)
    {
        return Err("原图内容已变化，请重新导入".into());
    }
    render_preview(&data, max_side)
}
fn render_preview(data: &[u8], max_side: Option<u32>) -> Result<Vec<u8>, String> {
    if max_side.is_some_and(|n| !(1..=2048).contains(&n)) {
        return Err("预览边长须为 1–2048".into());
    }
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Ok(formats::preview(data, max_side)?.0);
    }
    let header = inspect_image(data)?;
    if header.animated {
        return Err("不预览动画图片".into());
    }
    if max_side.is_none_or(|side| header.width.max(header.height) <= side) {
        return Ok(data.to_vec());
    }
    let bitmap = pngdeer::codec::decode(data).map_err(|e| format!("预览解码失败：{e}"))?;
    let scale = (f64::from(max_side.unwrap()) / bitmap.width.max(bitmap.height) as f64).min(1.0);
    let w = ((bitmap.width as f64 * scale).round() as usize).max(1);
    let h = ((bitmap.height as f64 * scale).round() as usize).max(1);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let src_row = (y * bitmap.height / h) * bitmap.width;
        for x in 0..w {
            let p = bitmap.pixels[src_row + x * bitmap.width / w];
            pixels.push([p.r, p.g, p.b, p.a]);
        }
    }
    Ok(encode_preview_png(&pixels, w as u32, h as u32, false))
}

#[cfg(test)]
mod tests;
