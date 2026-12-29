# PNGDeer Desktop

基于 [heydeer/pngdeer](https://github.com/heydeer/pngdeer) Rust 压缩核心的本地 PNG 桌面工具。目标平台为 macOS Apple Silicon 与 Windows x64，使用 Tauri 2 + React + TypeScript。

**当前为开发中的内部版本。** Windows 构建流水线不等于 Windows 实机验收；正式发布前请完成 [验收记录](docs/acceptance.md)。完整范围和任务见 [TODO.md](TODO.md)。

## 使用流程

1. 添加或拖入 PNG 图片、文件夹。
2. 选择自动质量或指定感知质量目标，选择输出位置。
3. 开始压缩，在列表中查看每个文件的结果。
4. 选择已完成图片，对比原图和结果，打开输出位置。

默认保留原图、遇到重名自动编号。过长文件名自动缩短为前缀加短摘要，已有压缩后缀不重复追加。停止队列会等待当前图片完成，再停止启动后续任务。重启保留设置，但不恢复任务队列。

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
| `crates/pngdeer-desktop-core/` | PNG 预检、压缩适配和安全输出 |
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
覆盖后仅提供压缩结果预览，不再提供原图对比。请在确认前自行备份。
