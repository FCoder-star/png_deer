# JPEG / JPG 与 WebP 支持：技术方案、TODO 与验收

日期：2026-10-28。本文保留设计基线；现已实现JPEG/WebP核心与界面，实际执行结果见 [acceptance.md](acceptance.md)，下面的阶段TODO不自动代表验收通过。

本方案由压缩引擎、核心架构、界面与验收三个子代理独立检查现有代码后交叉讨论，由主代理统一取舍。已有 PNG 功能与实际验收记录以 current-status.md、acceptance.md 为准；本文件不把建议能力记作已交付。

## 1. 产品范围与默认行为

| 输入 | 输出 | 建议默认行为 |
| --- | --- | --- |
| 静态 PNG | PNG | 保留现有 PNGDeer 感知质量搜索 |
| JPEG / JPG | JPEG / JPG | 照片有损重编码，使用独立编码质量设置 |
| 静态有损 WebP | WebP | 有损重编码，精确保留 alpha 通道 |
| 静态无损 WebP | WebP | 默认仍使用无损重编码，RGBA 必须完全相同 |
| APNG / 动画 WebP | 无 | 明确跳过，不能只保存第一帧 |

首轮只增加同格式压缩，不做 PNG→WebP/JPEG 等格式转换。JPEG 的 .jpg/.jpeg 是同一种格式，保留合法源扩展名；格式不匹配的扩展名依据实际格式纠正并提示。继续保持原图不变、输出不覆盖、目录结构保留、碰撞编号与长文件名缩短。

新编码候选连同保留的元数据计算完整体积。如果没有比原图小的安全候选，按现有约定输出原字节副本，并标记“无需压缩”；编码失败、元数据损坏、写入失败不可伪装成“无需压缩”。不保证每张图片都能减小，不固定承诺节省比例。

## 2. 源码核查与必须改动的原因

- `crates/pngdeer-desktop-core/src/lib.rs`：扫描后缀仅 png；结构检查仅 PNG；输出名硬编码 .png；压缩和预览仅调用 pngdeer 的 PNG codec。
- `src-tauri/src/lib.rs`：预览命令固定 `data:image/png`，full 模式返回原始字节。只扩展选择器会导致 JPEG/WebP 预览 MIME 错误。
- `src/types.ts`、`src/App.tsx`：target/fineSearch 表示 PNG 的感知目标/搜索，不能当作 JPEG/WebP 编码质量。
- `src-tauri/src/queue.rs`：顺序队列、设置冻结与安全完成事件可复用，导入去重目前没有统计报告。
- 目录扫描会排除设置的输出目录，且部分目录项读取错误被过滤；零新增不能直接等价于“没有支持的图片”。
- `vendor/pngdeer/src/webp.rs` 的入口仍然是 PNG 解码，主要提供 PNG→WebP 候选搜索；本地未启用依赖和导出。其中量化后像素的无损编码不等于原图像素无损，不能直接移用为 WebP 无损优化。

用户指定的 `/Users/shijunqi/Downloads/占位图` 在本次检查中被 macOS 拒绝读取，即使沙箱批准后仍然如此。因此目前不能认定该目录的真实格式，也不能承诺新增格式必然解决该目录的零数量问题。

## 3. 压缩适配层

建议将 desktop-core 按职责拆分，保持 vendor PNG 算法不变：

```text
导入 → 有界读取 / 格式识别 / 预检 → 任务队列
                                      ↓
                        冻结设置 / 输入指纹复核
                                      ↓
                PNG 适配器 | JPEG 适配器 | WebP 适配器
                                      ↓
                 解码验证 / 元数据核验 / 体积比较
                                      ↓
                 同目录临时文件 → 不覆盖发布
```

| 模块 | 职责 |
| --- | --- |
| formats/mod.rs | ImageFormat、ImageInfo、编码结果与按格式分派 |
| formats/png.rs | 封装现有 PNG 检查与 pngdeer 调用 |
| formats/jpeg.rs | JPEG 变体识别、解码、编码、元数据管理 |
| formats/webp.rs | RIFF/VP8/VP8L/VP8X 检查、动画/alpha 检测、编码与 mux |
| metadata.rs | 有界 EXIF/ICC 读取与输出保留策略 |
| scan.rs | 扫描、取消、去重候选、导入统计 |
| output.rs | 格式扩展名、文件名限制、临时写入与原子不覆盖发布 |
| preview.rs | 格式解码、方向与色彩统一、96px 缩略图与 2048px 适配预览 |

拆分按阶段进行，不能为了重构改变已有 PNG 结果语义。

### JPEG 引擎与质量

优先评估 MozJPEG 的 Rust 包装；它适合优化照片体积，但带本地 C 编译依赖。P0 必须在 macOS ARM64 与 Windows MSVC 验证解码/编码、错误捕获、SIMD 或非 SIMD 配置及打包，不能把开发机编译通过视为 Windows 支持。

首轮明确交付“JPEG 有损重编码”。质量 85 可作为试验起点，经样本验收再定默认，不表示视觉保真 85%，不等于 PNG SSIMULACRA2 目标 85。不默认大范围遍历多个质量档位，避免批量照片处理时间失控。

JPEG 无损优化必须是 DCT 系数级重写/熵编码优化；普通解码→重新编码即便 quality=100 也不是无损。系数级路径放在后续独立能力，未验证前不提供“JPEG 无损”按钮。色度抽样不得在没有说明与样本检查时统一降为 4:2:0；默认策略在 P0 对现有采样保持能力及照片/文字边缘样本核对后冻结。

### WebP 引擎与质量

优先直接封装 Google libwebp 的 Rust binding，选择能够访问完整配置、解码与 mux 的固定版本；简单 encode_rgba 包装若不能控制 exact/alpha 或管理 ICC/EXIF，不足以支撑本方案。

- VP8L/无损输入默认走无损，禁用 near-lossless，exact=1；输出解码 RGBA 与输入全等才可称无损。
- VP8/有损输入使用独立编码质量，80 仅作试验起点；alpha_quality=100，输出 alpha 与输入逐像素一致，保留全透明像素 RGB 的配置也需实测。
- quality=100 不是 WebP 无损模式；有损/无损必须是明确不同编码分支。
- method/effort 给保守默认，慢速档是否开放由性能数据决定。
- RIFF chunk 尺寸、padding、VP8X 标志和实际内容交叉检查；发现动画明确跳过。
- 输出用 mux 管理 ICC/EXIF 等块；完整容器长度参加体积比较，不能只比较压缩 payload。

## 4. 方向、色彩与元数据

这是正确性要求，不作为后续随意优化项：

1. JPEG 输出首选保留编码像素方向与原 EXIF Orientation，不重复旋转像素。输入和输出压缩尺寸按编码像素检查；预览另用应用方向后的显示尺寸。
2. JPEG/WebP 合法 ICC 与必要 Orientation 默认保留。首轮不额外暴露元数据设置，其他合法 EXIF/XMP 在容器能力和大小限制内保留；不宣称已清除 GPS 隐私数据。
3. 输出不是色彩转换产品：不偷偷去除 ICC、不把 Display P3/Adobe RGB 当 sRGB、不把 CMYK 直接当 RGB。
4. 预览统一应用 Orientation，并通过明确的色彩管理路径生成 sRGB 显示 PNG，再进行缩略/适配展示；full 模式也必须相同方向与色彩逻辑。建议评估 lcms2 / LittleCMS2，P0 验证后冻结。
5. 无法安全解释的 ICC、CMYK/YCCK、非常规 JPEG 位深/编码变体，先以明确原因跳过；不能有颜色错误却显示“压缩成功”。支持范围由真实解码器能力和样本确定。
6. 解析元数据必须限制总字节、段数、ICC 分片重组大小及算术溢出；异常不能触发无界分配。

透明 WebP 同时检查黑、白、棋盘背景的半透明边缘。有损模式 RGB 可变化，但 alpha 不可被背景合成或丢失。

## 5. 类型与接口建议

以下为设计字段，不是已存在接口，P0 后落地时统一 Rust/TypeScript：

- `ImageFormat = png | jpeg | webp`，MIME 由实际字节格式生成。
- `Task` 增加 `format`、`hasAlpha`、`webpEncoding`（lossy/lossless）、`orientation`、`displayWidth/displayHeight`、结构化 `reasonCode`。无法识别格式时允许空值，不能默认当 PNG。
- `Settings` 保留已有 PNG target/fineSearch/allow16Bit，新增 `jpeg: { quality }` 与 `webp: { mode: preserve|lossless|lossy, quality }`。默认 preserve；手动把无损 WebP 改为有损时在设置旁明确提示。
- 默认参数用 serde default 向后兼容旧设置，保存时做范围与枚举检查；未知设置版本有明确恢复提示。新字段参与批次冻结与失败重试，不能被界面中途改动。
- `EncodedImage` 携带实际格式、输出 bytes、outcome；不要使用含糊的 `png` 字段容纳 JPEG。
- `PreviewPayload` 建议包含 dataUrl、显示宽高、是否已应用方向；预览输出统一 PNG 时必须真的是 PNG 字节。路径仍只从任务 ID 解析，不开放任意文件读取。
- `ImportResult = { snapshot, report }`；report 区分新增任务数、队列重复数、不支持格式数、已排除目录数、读取错误数、跳过任务数与 cancelled。

### 导入报告口径

先用 png/jpg/jpeg/webp（大小写不敏感）作文件夹候选初筛，再依据内容识别实际格式并完成结构检查；不能只信扩展名。无扩展名/其他后缀默认不全盘解码扫描，作为不支持候选统计；后续如要“检查所有文件”需独立范围约束。

新增任务按入队 ID 去重计数；failed/skipped 任务也是可见新增任务，报告应同时给出其中失败/跳过数量，不能把同一个文件重复累加成多个“扫描文件”。目录错误单独计数，并保留有限条路径+原因明细，不堆积任意长度列表。取消时报告部分结果，不报成功扫描完毕。

零新增时必须给可解释提示，例如“新增 0 张，12 张已在队列”“找到 8 个不支持的文件”“所选目录是当前排除的输出目录”“无法读取目录，请检查系统文件访问权限”。输入目录与指定输出目录相同时，明确提示冲突，不能静默跳过。

## 6. 界面方案

- 选择器和拖入说明统一为 PNG / JPG / JPEG / WebP；文件夹允许混合格式。
- 队列不增加宽列，在原尺寸说明旁显示小型格式标签。现有缩略图、对比分界线、进度动画复用。
- 压缩设置增加紧凑 PNG / JPEG / WebP 参数切换，默认使用推荐值；切换页签只是编辑该格式参数，不是转换格式，也不筛掉队列其他格式。
- PNG 保留“自动质量/感知目标”；JPEG 显示“编码质量”；WebP 显示“保持原编码类型/无损/有损”，仅有损时显示编码质量。PNG 的“精细搜索”“16 位降位”限定在 PNG 设置内。
- 默认设置仍需在 1240×820 与 920×640 视口可用，不恢复宣传卡片或增加无功能占位。
- 真实进度按终态任务数推进，不模拟编码内部百分比；单张耗时较长时动画仍表示工作中。

## 7. 实施 TODO 与依赖顺序

### P0：选型验证（其结论决定后续实施）

- [ ] 锁定 JPEG/WebP/CMS 候选库版本、来源、许可证与本地构建依赖。
- [ ] macOS ARM64 和 Windows x64 MSVC 分别做最小解码→编码→验证试验，记录工具链、产物和错误样本结果。
- [ ] 验证 JPEG error/panic 不使主应用退出；检查 MozJPEG wrapper 的 unwind 要求，不启用与它不兼容的 panic=abort。
- [ ] 验证 JPEG ICC/Orientation/采样保留与 WebP exact/alpha/mux 行为，不以 API 参数名称替代真实像素检查。
- [ ] 验证色管方案；未通过之前不声称支持任意 ICC 照片。
- [ ] 记录 12/20/24/48MP 图片的耗时和峰值 RSS，覆盖压缩与预览并存。现有 20MP / 128MiB 先保持，并明确超限原因；提高上限必须有内存依据。
- [ ] 用包含照片、文字、渐变、透明边缘的样本决定质量默认值与色度抽样；不承诺固定压缩率。

### P1：通用格式与可解释导入

- [ ] 引入 format/info 类型、格式预检、结构化原因及 ImportReport。
- [ ] 扩展后缀过滤、修正 MIME 与输出扩展名规则。
- [ ] 旧设置迁移与队列冻结兼容；输出目录排除与读取失败必须有报告。
- [ ] 保留既有 PNG 回归测试，新增格式识别、名称冲突和报告计数测试。

### P2：JPEG 与 WebP 适配器（接口冻结后可并行）

- [ ] JPEG 编码器与元数据回写，实现体积回退、输出解码核验。
- [ ] WebP 有损/无损分支与 mux，实现动画拒绝、alpha/RGBA 校验。
- [ ] 共用输入指纹复核、临时文件、atomic no-clobber；适配器不得自行覆盖文件。
- [ ] 共用预览方向/色彩流水线与显示尺寸，缩略图继续串行按需读取。

### P3：桌面集成

- [ ] 文件选择、混合队列、按格式设置与错误提示。
- [ ] 96px 缩略图、2048px 适配预览、受限原尺寸预览与直接拖动对比。
- [ ] 逐项验证停止、继续、失败重试、退出与设置持久化。

### P4：验收与交付

- [ ] 扩展有来源/许可的确定性测试素材与 manifest，不提交用户私人照片。
- [ ] Rust 行为测试、前端构建、格式检查；双平台构建与原生实测分开记录。
- [ ] 更新 TODO/architecture/acceptance/licensing/release，重新生成 App、Windows 包及校验和。
- [ ] macOS 与 Windows 均在无开发工具机器上验证离线压缩；不能只验证动态库存在于开发机。

## 8. 验收矩阵与通过条件

| 编号 | 场景 | 验收标准 |
| --- | --- | --- |
| I01 | 三格式混合目录、大小写后缀、中文/空格/emoji、递归开关 | 新增数/格式/路径正确；关闭递归不纳入子目录 |
| I02 | 重复目录、文件与目录交叉选择 | 不重复入队，报告重复数 |
| I03 | 空目录、非支持文件、输出目录排除、无权限、扫描取消 | 每种原因独立报告，不把读取拒绝解释成格式问题 |
| I04 | JPEG 内容 .png 后缀、随机字节、空文件 | 真实格式识别并纠正输出后缀；无效输入明确失败 |
| J01 | 8 位 baseline/progressive、RGB/灰度、奇数宽高 | 正确编码；独立解码器验证尺寸和格式 |
| J02 | EXIF Orientation 1–8，四角不对称标记 | 缩略图/适配/100%/200%/外部查看方向一致，分界对齐 |
| J03 | sRGB、Display P3/Adobe RGB、多段 APP2 ICC | 输出 ICC 与方向符合保留策略；预览使用验证后的色管；不支持时明确跳过 |
| J04 | CMYK/YCCK、12 位、算术 JPEG、异常 ICC | 按首轮支持边界跳过；不反色或错误成功 |
| J05 | 高度压缩原图、编码质量边界、重复压缩 | 不保证节省；候选不更小时原字节回退，不声称重编码无损 |
| W01 | VP8/VP8L/VP8X、无透明与有透明 | 正确识别源编码类型，默认不将无损源降为有损 |
| W02 | 无损 WebP，全透明且 RGB 非零 | 解码 RGBA 逐字节全等，不能只看截图 |
| W03 | 有损 WebP、半透明渐变/阴影/彩色边缘 | alpha 全等；黑白/棋盘背景无新增黑白边，RGB 质量人工复核 |
| W04 | 动画 WebP、未知容器块、ICC/EXIF/XMP | 动画不压平；元数据按策略保留，无法安全保留则解释原因 |
| F01 | 截断 JPEG、坏熵数据、RIFF 长度/padding 溢出 | 单文件失败，队列继续，应用不崩溃 |
| F02 | 超128MiB、超20MP、伪造大尺寸、WebP单边上限 | 大内存分配前拒绝；边界值行为可重复 |
| S01 | 原文件与已有输出、长中文名、.jpeg 后缀长度、大小写冲突 | 哈希不变；自动编号；实际格式/扩展名一致 |
| S02 | 源文件变化/移动、符号链接、不可写/磁盘满/输出被占用 | 安全失败，不发布半成品，不覆盖原图/已有文件 |
| Q01 | 混合队列停止/继续/重试/退出、运行中编辑参数 | 冻结参数一致；完成当前项再停；成功项不重复执行 |
| U01 | 缩略图滚动、反复开关预览、拖动分界线和键盘缩放 | 图片方向/颜色一致，无旧任务预览串图，错误可见 |
| P01 | 1000项目录、20MP、100次预览切换 | 队列仍可操作；无整批像素缓存；关闭后内存不持续单调增长，记录RSS与耗时 |
| X01 | macOS ARM64 原生 App，离线且无开发依赖 | 实测导入/预览/压缩/停止/关闭，不用浏览器模拟代替 |
| X02 | Windows x64 MSVC 包、无开发环境机器 | 无漏打包的DLL/外部CLI依赖，WebView2前提明确 |
| X03 | Windows 长路径/Unicode/文件锁、100/150/200%DPI | 错误正确、布局不截断、预览与输出可用 |
| R01 | 原23项测试、PNG实际素材、旧设置迁移 | PNG安全性与原语义不退化，既有偏好保留 |

验收产物：fixture manifest（来源、许可、生成工具版本、SHA256）、输入/输出格式与尺寸、Orientation、ICC摘要、字节数、原文件哈希、RGBA/alpha比较结果、时间/RSS、平台工具链与构建日志。照片视觉质量需要真实授权照片，不用合成色块代替。双平台不强求压缩文件二进制一致，但安全与格式语义必须一致。

现有23项Rust测试证明旧功能；本方案未执行新格式测试。当前Windows工作流只是已配置，不构成新功能或安装包验收通过。

## 9. 引擎备选、构建与许可证审查

- JPEG 首选：`mozjpeg` + `mozjpeg-sys`。验证失败时，备选 `jpeg-encoder` + 经验证的受限解码器；接受压缩率/速度差异，仍不得称为JPEG无损。备选版本、元数据API与许可证尚未核定。
- MozJPEG Rust README 声明其错误处理依赖 unwind；当前 workspace 未设置 panic=abort，但最终产物还需坏文件实测。C工具链与x86 SIMD/NASM需求根据锁定版本features确定，不能要求终端用户安装编译器。
- WebP 可用 `webp::encode_advanced` 加受控 libwebp/mux 封装；简单 lossless API 默认 exact 可能不满足隐藏 RGB 保留。输入采用非预乘 RGBA，校验长度乘法溢出；WebP编码最大单边为16383，不能只看总像素。
- 预览 LittleCMS2 本体 MIT；Rust wrapper、静态链接方式和实际传递依赖许可按锁定版本复核。
- 子代理在线核查的许可线索：webp crate 为 MIT/Apache-2.0；mozjpeg-sys 清单列 IJG AND Zlib AND BSD-3-Clause；libwebp 有 BSD-style 许可及 PATENTS。分发时收集真实版本的 LICENSE/COPYING/PATENTS/AUTHORS，不用本项目MIT代替。
- 未知 WebP chunk 无法可靠保留时明确跳过；JPEG也不能盲拷所有APP标记导致JFIF/Adobe结构重复。
- 编码与预览共享总内存预算，单独的preview mutex不等于控制了压缩+预览的总峰值。48MP仅一个RGBA缓冲约192MB，是否放宽现有20MP限制必须单独验收。

## 10. 方案沟通结果与依据

| 议题 | 讨论后的决策 |
| --- | --- |
| 是否仅改文件选择器 | 否；扫描、格式识别、编码、输出扩展名、预览和元数据都要改 |
| 是否直接启用上游WebP | 否；可参考参数策略，但它是PNG输入流程且含量化候选 |
| 三种格式是否共用“质量85” | 否；PNG感知目标与JPEG/WebP编码质量分开 |
| JPEG是否先承诺无损 | 否；首轮有损重编码，系数级优化另验收 |
| WebP无损标准 | 完整RGBA全等，包含全透明像素隐藏RGB |
| 预览是否直接返回原文件 | 统一方向与色管后输出显示PNG；避免fit/full偏色错位 |
| 新格式是否解决所有零导入 | 否；必须同时报告目录排除、重复和读取失败等实际原因 |
| 如何并行开发 | P0固定接口后，JPEG/WebP适配器与UI/QA可并行；公共模型/安全输出由单一负责人维护 |

本地依据：`vendor/pngdeer/UPSTREAM.md`、`vendor/pngdeer/src/webp.rs`、desktop-core、Tauri命令、队列及前端源文件。

引擎代理本轮查阅的上游资料（随master/main变化，实施时必须锁定版本并复查）：

- https://github.com/kornelski/mozjpeg-rust/blob/master/README.md
- https://github.com/kornelski/mozjpeg-sys/blob/master/Cargo.toml
- https://github.com/jaredforth/webp/blob/master/src/encoder.rs
- https://github.com/jaredforth/webp/blob/master/README.md
- https://github.com/webmproject/libwebp/blob/main/src/webp/encode.h

下一步是P0编解码与双平台验证。该文档已可作为实现任务拆分依据，尚不代表新格式已可导入或压缩。
