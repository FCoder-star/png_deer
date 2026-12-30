# 桌面架构与接口约定

此文档描述本轮接入架构，最终能力以代码、测试结果和 acceptance.md 为准。

## 边界

React 负责用户操作与展示；Tauri 后端持有任务真实状态，执行队列并管理系统能力；独立 Rust core crate 负责 PNG 预检、压缩与安全落盘。上游算法直接复用，桌面 UI 不实现另一套量化算法。

```text
React 界面
  ├─ command → Tauri 应用状态 / 队列
  └─ queue-update ← 完整状态快照
                     └─ 阻塞工作线程 → desktop-core
                                          ├─ 文件预检
                                          ├─ 固定版本 pngdeer
                                          └─ 临时文件 + 不覆盖发布
```

一次仅处理一张图片，但 pngdeer 内部可自行使用线程。停止是调度停止，不是任意中断文件写入。

## 前后端数据

序列化字段为 camelCase。

`Settings` 包含 `target`（null 为自动）、`fineSearch`、`recursive`、`allow16Bit`、`outputDir`（null 为源目录）、`preserveStructure`、`suffix`。

`Task` 包含路径及来源根目录、原始字节数、宽高/位深、修改时间、生命周期状态、结果路径/体积、outcome 和耗时。路径只在本地使用，不应写入远程遥测。

快照结构：`{ tasks, running, stopping, settings }`。前端不通过推算进度自行把某项标记完成；只有后端成功发布输出后才完成。

| 命令 | 作用 |
| --- | --- |
| `get_snapshot` | 获取启动或恢复连接时的真实状态 |
| `import_paths` | 使用给定设置扫描并加入任务 |
| `start_queue` | 冻结设置并开始顺序执行 |
| `stop_queue` | 当前项结束后停止后续调度 |
| `retry_failed` | 将失败项恢复等待 |
| `remove_task` / `clear_completed` | 管理可移除任务 |
| `save_settings` | 校验并保存本地偏好 |
| `reveal_output` | 定位任务对应输出文件 |
| `preview_image` | 仅为当前选择项获取受控预览资源 |

## 结果语义

`waiting/processing/completed/failed/skipped` 描述生命周期；`hit/miss/exact/lossless/original` 描述压缩结果，两者分离。上游搜索报告不一定对应最终回退文件，不直接宣称其分数为最终图片质量。

成功输出体积不得大于原图；original 表示原字节副本。不能以“无需压缩”掩盖写入失败。

## 文件与资源保护

- 在大内存分配前检查输入大小、PNG 尺寸和位深，拒绝动画和不支持的输入。
- 不递归跟随符号链接；同一路径去重，输出目录不参与本批扫描。
- 批次运行时不重新读取可变 UI 设置；输入变化或消失时报告失败。
- 临时文件置于目标目录，使用不覆盖发布，冲突编号后再尝试；不能用覆盖 rename。
- 预览只服务已加入任务的路径，不提供任意路径读取 API。
- 大图预览与压缩内存分别控制，缓存需释放；默认顺序处理不等于没有内存风险。
- 首版不恢复历史队列，不进行不受限的临时文件清理。

## 平台声明

macOS 和 Windows 共用 Rust 核心并不证明安装、原生交互和字节输出已一致。CI 负责目标平台编译测试；Windows WebView2、DPI、文件占用、离线安装以及 macOS 签名/公证必须独立验收。


## 多格式实现更新（2026-10-28）

已新增独立 `formats.rs` 适配器：MozJPEG处理JPEG、libwebp高级配置与mux处理静态WebP，PNG仍沿用原核心。`Settings`新增jpeg/webp子配置；旧schema1读取后补默认，保存schema2。`Task`新增格式、显示尺寸、透明度和源WebP编码类型，前端不混用PNG感知目标与编码质量。

`import_paths`现返回 `{snapshot, report}`，区分新增/更新/重复/不支持/排除/不可读/取消，错误明细限量。源指纹改变后重新导入可更新任务。`preview_image`返回 `{dataUrl,width,height}`；JPEG/WebP统一方向与LittleCMS sRGB显示PNG，PNG保留原预览路径。

编码与预览共用image_gate，等待锁时不持队列锁；停止可阻止下一张开始。输出仍保留原文件、按实际格式扩展名、同目录临时写入并不覆盖发布；安全候选不小于原图时输出原字节副本。新引擎为静态链接，App不需要Pillow或外部图片CLI。

## 批量调度与性能架构更新

- 队列执行改为常驻工作池流式调度与 `Condvar` 唤醒：总并发上限为 `cores.clamp(1, 8)`，PNG 因核心内部多线程单独限制为 `(cores / 2).clamp(1, 2)`，空余槽位由 JPEG/WebP 即时补位；内存预算按实时在途任务和活跃预览预留动态扣减。
- 原全局 `image_gate` 互斥锁替换为有界 `PreviewBudget`（最多 2 路并发、192 MiB 预留上限），预览与压缩不再互相阻塞；JPEG/WebP 预览采用解码期缩放与原地 LittleCMS 转换，前端分离缩略图与大图预览 LRU 缓存并限制缩略图 2 路并发。
- 后端事件除全量 `queue-update` 和增量 `queue-delta` 外，新增轻量级 `queue-meta` 用于扫描/启停/暂停/设置保存等纯元数据切换，前端按 `revision` 统一保序合并。
- `scan_report` 改为确定性 DFS 收集路径后分块并行校验，`validate_output_directory` 对父目录和 `source_root` 去重规范化；`vendor/pngdeer` 的位精确热路径优化记录见 `vendor/pngdeer/UPSTREAM.md`。

