# 验收记录

当前文档是执行记录入口，未附证据的项目均为“未执行”，不能当作已通过。完整用例 A01—A38 见 [TODO](../TODO.md#7-详细验收用例)。

## 当前执行状态

| 项目 | 状态 | 证据 |
| --- | --- | --- |
| 测试 PNG 生成脚本 | 通过（2026-10-28，本机） | 连续生成两次一致；15 个文件哈希/长度通过；10 个正常 PNG 的 CRC 与解压行长度通过；5 个异常输入保留故障 |
| Rust 真实核心与文件安全测试 | 通过（本机） | 核心 20 项、桌面队列与配置 3 项通过；含长文件名与 Unicode 回归 |
| Rust 桌面 crate 编译检查 | 通过（2026-10-28，主代理执行） | macOS ARM64 / Rust 1.99.1，`cargo check` 真实完成，约 50 秒；不等于测试或 App 已运行 |
| TypeScript / 生产前端构建 | 通过（2026-10-28，主代理执行） | `npm run build`；仅证明前端构建，不代表原生主流程 |
| 浏览器界面检查 | 已执行（主代理） | 仅界面布局截图检查，不替代 Tauri 原生验收 |
| Rust 格式检查 | 通过（2026-10-28） | `cargo fmt -p pngdeer-desktop -p pngdeer-desktop-core -- --check`，退出码 0 |
| macOS 原生主流程 | 部分验证 | `.app` 构建并启动，进程正常；原生 UI 自动化服务启动失败，系统对话框/拖拽/退出交互未完成自动验收 |
| macOS 内部应用包 | 已生成 | ARM64 `.app`；仅 ad-hoc/linker 签名，无开发者签名/公证，非正式发布包 |
| Windows MSVC 构建及测试 | 未执行 | CI 配置不构成执行证据 |
| Windows 原生主流程 / DPI | 未执行 | 需要 Windows 实机或 VM |
| Windows 无 WebView2 离线安装 | 未执行 | 需要干净 Windows 环境 |
| 签名与公证 | 未执行 | 内部包不能冒充签名发布包 |

上游源码完整性：核心代理按固定提交 Git blob SHA 检查 34 个 vendor 上游文件，仅 Cargo.toml 和 src/lib.rs 为记录在案的集成改动，其余 32 个内容一致。此项不是编译或功能测试。

格式化只对两个桌面 package 执行。`cargo fmt --all` 可能遍历 path 依赖，workspace 的 exclude 不足以保证 vendor 不被改写；本轮发现后由核心代理恢复上游文件，并使用限定 package 命令检查。

## 复现步骤

```sh
python3 scripts/generate-fixtures.py --output artifacts/fixtures
cargo test --workspace --locked
cargo fmt -p pngdeer-desktop -p pngdeer-desktop-core -- --check
npm run build
npm run tauri dev
```

在 App 中导入 `artifacts/fixtures`，开启递归，使用单独的输出目录：

1. 普通、渐变、透明、灰度和中文路径图可加入；重复路径不重复加入。
2. APNG 跳过；16 位默认跳过；损坏与伪 PNG 不导致整批崩溃。
3. 自动模式处理，核对完成数量、输出尺寸和体积；源文件哈希保持不变。
4. 透明图分别用深色、浅色背景对比，检查边缘与阴影。
5. 重复处理到同一目录，验证冲突编号和既有输出哈希不变。
6. 单独运行有效大图/批次，点击停止，确认仅当前项完成，剩余项等待。
7. 关闭并重新启动，设置恢复，队列不恢复。
8. 在离线状态重复导入、压缩和预览。

生成目录内包含特意构造的异常输入，预期拒绝是通过，不是功能失败。默认小型 fixture 无法证明性能和实际大图能力，另执行 performance.md 的矩阵。

## 每次执行记录模板

```text
日期 / 执行人：
App 版本 / 源码 SHA / 核心 SHA：
OS / 架构 / CPU / 内存 / WebView：
用例 ID / 样本 SHA-256：
步骤：
实际结果：
结论：通过 / 失败 / 阻塞 / 未执行
证据：日志、截图、输入输出哈希、安装包校验和
缺陷及回归记录：
```

涉及只读目录、磁盘不足或强制终止等故障注入，只对隔离测试文件执行，不使用真实项目素材。Windows 和 macOS 必须分别留存结果；不适用项必须说明原因。


## 2026-10-28 本机补充记录

- 环境：macOS 14.2 / ARM64，Rust 1.99.1，Node 25.1.0。
- `cargo check -p pngdeer-desktop` 通过。
- `cargo clippy -p pngdeer-desktop -p pngdeer-desktop-core --offline --no-deps -- -D warnings` 通过。
- 真实核心 fixture smoke：8 个成功输出、7 个预期拒绝/跳过、0 个意外失败。
- 示例：gradient 49,316 → 4,991 字节；transparent 49,316 → 1,500 字节；tiny 73 → 73 字节并报告 original。这些是小型合成样本，不代表实际素材平均收益。
- 长文件名修复：常规短名保留，超长名截短并追加 8 位摘要，已有压缩后缀不重复添加。5 项新增回归包含中文、ASCII、同前缀不同名称和真实输出。
- 原生自动化服务连续两次无法启动；不能把浏览器布局截图替代原生端到端验收。Windows 未运行 CI/实机，不声称 Windows 安装包已构建。

- 莫兰迪配色：暖灰米色背景、鼠尾草绿主色、灰蓝/陶土/灰紫辅助色；前端构建通过，浏览器视觉复核完成。主按钮文字对比度约 4.55:1，辅助文字约 4.71:1。图片浅色预览保留纯白用于透明边缘检查。

## 本轮交付产物

- 应用：`target/release/bundle/macos/PNGDeer Desktop.app`（ARM64，约 8.62 MiB）。
- 压缩包：`artifacts/PNGDeer-0.1.0-macos-arm64.zip`（约 3.1 MiB）。
- 校验和：`artifacts/SHA256SUMS.txt`。
- 最终构建日志：`artifacts/macos-build.log`，release 构建成功。
- 最终测试日志：`artifacts/rust-tests.log`，3 + 20 项通过，0 失败。
- 包含莫兰迪配色与长文件名修复；正在运行的旧实例需关闭后重新打开新应用才能更新。

## 最新配色替换：轻奢经典撞色

根据用户最新要求替换莫兰迪：主按钮 `#81D8D0`（深色文字 `#173C39`，7.27:1），辅助按钮 `#ED8428`（深色文字 `#33200F`，5.86:1），错误文字 `#B32725`（浅红底，5.58:1），香槟金文字/底色约 4.94:1。暖白和炭黑作为中性底色；应用图标同步更新。前端生产构建和浏览器截图检查通过。本次只调整视觉样式，沿用已有压缩逻辑测试结果。

## 窗口关闭修复

用户反馈点击 macOS 左上角关闭按钮无响应。核对当前 @tauri-apps/api/window.js，onCloseRequested 在事件未被 preventDefault 时调用 destroy()，而主窗口 capability 仅授权 allow-close，缺少 allow-destroy。补充仅对 main 窗口生效的 core:window:allow-destroy；不变更处理中确认和等待退出逻辑。需在新版应用验证空闲关闭、处理中取消关闭、完成当前任务后退出。

关闭修复构建结果：macOS release 应用重新打包成功，生成的 capabilities.json 已包含 main 窗口 allow-destroy。原生UI自动化服务仍无法启动，尚未自动执行真实点击关闭场景，不将构建通过等同于实机验收通过。

## 设置栏精简与高度适配

删除下一批设置副标题、推荐自动标签、自动模式解释、文件名示例、原目录重复说明、底部本地处理宣传卡；保留16位降位精度提示，精细搜索说明移至悬停提示。桌面布局使用固定视口、独立内容区滚动，压缩页头/底栏/分组留白。浏览器DOM布局验证：1240×820设置面板clientHeight=scrollHeight=688；920×640默认自动模式clientHeight=scrollHeight=508，保存按钮底部522、底栏顶部572，全局无滚动。920×640手动质量展开后保存按钮仍可见（底部566.5），面板内容高度517，允许极少量内部滚动；额外输出路径选项或长任务列表可单独滚动，不推走底部操作栏。原生最小窗口仍需实机复验。

## JPEG/JPG 与 WebP 扩展：2026-10-28

已执行：

- `npm run build`、Rust格式检查、Clippy `--no-deps -- -D warnings`通过。
- `cargo test --workspace --locked --offline`：42项通过（desktop 5 + core 37）。包括新引擎、混合队列安全输出、设置迁移、重导入、无损RGBA/有损alpha、ICC/方向和损坏熵流处理。
- 固定Pillow12生成25项素材，core真实处理18张成功、6张预期拒绝、0意外失败；另1项文本不支持。manifest本身也为非图片。
- Pillow独立检查18个输出：真实格式/尺寸/EXIF方向/ICC一致、WebP alpha一致、无损RGBA一致、25个输入哈希未改变。记录：`artifacts/format-output/independent-verification.json`。
- core导出18张full预览与18张96px缩略图，独立EXIF/CMS对比通过；覆盖JPEG方向1–8。记录：`artifacts/format-previews/independent-preview-verification.json`。
- 浏览器真实操作PNG/JPEG/WebP页签，920×640默认WebP侧栏clientHeight=scrollHeight=508，无需滚动，保存按钮可见。此项为布局验证，不是原生压缩点击验收。
- 20MP生成JPEG/WebP实际压缩均成功；debug构建观察约4.7秒/40.3秒（受同时编译影响，非正式性能基准）。仍保持20MP/128MiB限制。

尚未通过/环境限制：

- 原生CUA调用失败：`Sky Computer Use service startup request failed`，未宣称原生导入、缩放、退出操作通过自动测试。
- Windows x64 CI已加入生成素材、真实核心压缩与独立解码验证，但本机不能执行Windows运行验收。
- CMYK/YCCK、非常规JPEG编码、动画WebP/APNG、无法安全解释的元数据被明确拒绝；不提供跨格式转换。
- ICC检查目前覆盖有效sRGB、异常ICC与转换代码，广色域真实照片的视觉校色、海量目录和24/48MP性能认证仍待专项验收。

打包结果：macOS ARM64 App构建成功（9.79MiB）。`otool -L`核查只依赖系统framework/dylib，未发现Homebrew JPEG/WebP/LCMS运行依赖；已检查新增许可文件存在于App Resources/licenses。此检查不替代干净机器安装验收。

20MP测试补充：独立core debug进程最大RSS 276,545,536字节（约264MiB），peak memory footprint约272MiB；同机同时生产编译导致本轮约11.4秒/63.8秒，不能作为正式速度承诺。记录`artifacts/format-performance-measured.log`；仍未放宽20MP限制。
