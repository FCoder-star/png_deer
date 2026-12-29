# PNGDeer Desktop

基于 [heydeer/pngdeer](https://github.com/heydeer/pngdeer) Rust 压缩核心的本地 PNG、JPEG 和 WebP 图片压缩工具。目标平台为 macOS Apple Silicon 与 Windows x64，使用 Tauri 2 + React + TypeScript。

**当前为开发中的内部版本。** Windows 构建流水线不等于 Windows 实机验收；正式发布前请完成 [验收记录](docs/acceptance.md)。完整范围和任务见 [TODO.md](TODO.md)。

## 使用流程

1. 添加或拖入静态 PNG、JPEG、WebP 图片或文件夹。
2. 选择自动质量或指定感知质量目标，选择输出位置。
3. 开始压缩，在列表中查看每个文件的结果。
4. 选择已完成图片，对比原图和结果，打开输出位置。

默认保留原图、遇到重名自动编号。过长文件名自动缩短为前缀加短摘要，已有压缩后缀不重复追加。暂停和停止都会等待已启动的图片处理完毕。暂停后可继续，停止后再次启动会重新检查覆盖权限。右键任务可以预览、定位文件、复制路径或按新设置重新排队。失败列表可按错误原因筛选和重试。

### 压缩选项

- PNG 极速模式用约 9 万像素的预览做参数搜索。智能模式默认使用约 35 万像素的搜索预览，自动质量且不设体积上限时，对最多 256 种 RGBA 颜色的图片优先做无损优化。精细模式在原尺寸上搜索。无损模式跳过有损量化，文件元数据可能改变。
- JPEG 使用编码质量。WebP 可保持原编码类型，或指定有损、无损。所有格式在候选文件没有变小时保留原始字节。
- 目标上限可留空。1 KB 按 1024 字节计算。已达标时保留原始字节。有损编码最多尝试四轮，每轮从原图开始，质量目标最多降低 30 点，降档时最低为 50，起点低于 50 时不再降档。未达标会标记失败，不写文件。
- 覆盖前可勾选备份，实际替换前在旁边保存原文件名加 `.bak`。已有同名备份时该任务失败，避免覆盖旧备份。恢复时可手动移除备份扩展名。
- 预览中可以开启 3 倍放大镜。差异图以当前预览为输入，最长边限制为 1536 像素，以 RGBA 通道最大差异着色。暗色表示相近，亮色表示差异较大。它适合定位差异，不能证明像素完全一致。

### 批量与恢复

- 同时处理的文件数受逻辑 CPU 数和内存预算限制，上限为 4。按可用内存的四分之一和 768 MiB 中的较小值估算批次容量，至少允许一个符合输入限制的任务。实际峰值随编码器和图片内容变化。队列速度与剩余时间按开始或继续后的平均处理速度估算。
- 默认不记住文件路径。开启「在本机记住未完成图片路径」后，应用将等待和处理中的文件路径保存在本地 WebView 存储中。重启后可以手动重新导入，按当前设置重新扫描，原文件夹层级、旧参数和覆盖授权不随路径恢复。关闭该选项会清除记录。

### 图片处理边界

- 使用有损 PNG 量化及无损回退，不承诺所有图片像素不变或都能压小。
- 输出宽高不变。标准搜索在预览图上选择参数；精细搜索使用原尺寸，可能更慢。
- APNG 动画跳过；16 位 PNG 默认跳过，显式允许后会按核心能力转换到 8 位。
- 质量目标是感知评分，不是百分比；不可达目标会显示提示。
- 图片不上传服务器；运行依赖安装完成后压缩无需联网。

## 本地开发

需要 Node.js 22+、npm、当前 Rust stable 工具链。

- macOS：安装 Xcode Command Line Tools。
- Windows：安装 Visual Studio C++ Build Tools（MSVC/Windows SDK）和 WebView2。
- 首次安装依赖及构建需要网络；运行期不需要压缩服务。

若 macOS/Linux 安装 Rust 时没有修改 PATH，先在当前终端执行 `source "$HOME/.cargo/env"`；Windows 重新打开终端后确认 `cargo --version` 可用。本机为处理网络超时使用的 `.cargo/config.toml` 镜像配置属于本地设置，不提交到仓库，CI 使用官方 registry。

Windows 安装包配置为嵌入 WebView2 离线安装器，构建时会下载该运行时并增大安装包；尚需在缺少 WebView2 的干净 Windows 环境验证离线安装结果。

```sh
npm install
npm run tauri dev
```

仅检查前端或预览布局：

```sh
npm run build
npm run dev
```

浏览器预览不能代替桌面端压缩验证，系统文件操作与 Rust 后端仅在 Tauri 中可用。

### 测试与打包

```sh
python3 scripts/generate-fixtures.py --output artifacts/fixtures
cargo test --workspace --locked
cargo fmt -p pngdeer-desktop -p pngdeer-desktop-core -- --check
npm run build
```

格式化请显式限定这两个桌面 package，不使用 `cargo fmt --all`，避免对 vendored path 依赖产生无关改动。

macOS 内部应用包：

```sh
npm run tauri -- build --bundles app
```

Windows x64 安装程序（在 Windows 环境执行）：

```powershell
npm run tauri -- build --bundles nsis
```

也可使用 `npm run tauri build` 按 Tauri 配置构建默认包。产物位于 `target/release/bundle/`；显式指定 `--target` 时位于对应目标子目录。

`.github/workflows/ci.yml` 在 macOS 和 Windows runner 上进行构建与测试，产物作为短期内部 artifact 保存，不创建公开 release。正式签名、公证和干净环境验收见 [发布清单](docs/release.md)。

## 项目结构

| 路径 | 职责 |
| --- | --- |
| `src/` | React 桌面界面、设置和图片对比 |
| `src-tauri/` | 本地命令、后台队列、设置持久化和系统集成 |
| `crates/pngdeer-desktop-core/` | 图片预检、压缩适配和安全输出 |
| `vendor/pngdeer/` | 固定版本的上游 Rust 核心与其补丁依赖 |
| `scripts/generate-fixtures.py` | 可重复生成的正常与异常 PNG 测试素材 |
| `docs/` | 架构、验收、性能及发布记录 |

## 上游与许可

压缩算法来自 heydeer/pngdeer；固定版本和本地改动以 vendor 内的来源说明为准。上游 MIT 许可随源码保留。依赖保留各自许可，见 [来源与许可](docs/licensing.md)。本桌面项目不是上游官方发布版本，正式发布前需确定名称和发布归属。



### 输出目录与原图覆盖

保存方式有三种：

- 输出到指定目录：保留原文件名；遇到同名文件自动编号。不能选择队列中任何图片的源目录（含导入文件夹根目录和目录别名），选目录、追加导入、开始压缩时均检查。
- 直接覆盖原图：开始前显示将覆盖的图片数量并要求确认；取消不会启动队列。确认仅对本次启动有效，不保存到偏好设置。
- 保存到原目录并增加后缀：必须填写合法且非空的后缀，遇到同名文件自动编号。

覆盖时先完成压缩和验证、写入临时文件，再替换原图；源文件发生变化时拒绝覆盖。
覆盖后仅提供压缩结果预览，不再提供原图对比。请在确认前检查备份选项。
