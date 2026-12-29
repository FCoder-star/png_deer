# 来源与许可记录

## 压缩核心

- 来源：https://github.com/heydeer/pngdeer
- 本轮固定提交：`43625e3d46ba25b6e1633d8c4b0552a037b91d86`，与 `vendor/pngdeer/UPSTREAM.md` 一致。
- 上游许可：MIT，保留 `vendor/pngdeer/LICENSE`。
- 上游带有 `fast-ssim2` 本地补丁；须保留其 LICENSE、PATCHES 和来源信息，不能只复制算法文件而丢弃许可。
- 本地集成移除上游 workspace/profile、禁用自动二进制、将 fast-ssim2 指向本地补丁；移除 WebP 功能依赖和导出，仅保留 PNG 产品范围。详细变更见 `UPSTREAM.md`。
- 桌面层的适配不意味着获得上游官方发布或商标使用授权。

## 测试素材

`scripts/generate-fixtures.py` 使用 Python 标准库生成色块、渐变、透明图和异常 PNG，没有复制第三方图片。manifest 记录每个文件的哈希、字节数、维度与预期行为。性能或视觉测试以后引入的图片需另附来源和许可，不将私人截图打包发布。

## 发布前依赖审计

- [ ] 依据 `Cargo.lock` 与 `package-lock.json` 导出实际依赖清单。
- [ ] 保留 Tauri、React、Rust 图像编码库及系统运行时的适用许可。
- [ ] 收集需要随二进制分发的 copyright / notice 信息。
- [ ] 检查 WebView2 分发条款，确认所选运行时分发方案。
- [ ] 记录 vendor 修改，不以上游许可证代替新增桌面代码的许可决策。

此文件是来源台账，不代表全部依赖审计已经完成。

## JPEG / WebP / 显示色管扩展（2026-10-28）

实际 Cargo.lock 已锁定并在本机编译：mozjpeg 0.10.13 / mozjpeg-sys 2.2.3、webp 0.3.1 / libwebp-sys 0.9.6、lcms2 6.2.0 / lcms2-sys 4.0.7。此扩展独立于 vendor PNGDeer 中未启用的 PNG→WebP 搜索模块。

`licenses/` 已收集所用 Rust 包和 C 库发行包中的许可正文，Tauri resources 将这些文件随 App 分发。包括 MozJPEG wrapper 及 sys、webp MIT/Apache-2.0、libwebp COPYING/PATENTS/AUTHORS、LittleCMS2 与 wrapper LICENSE。该记录不替代全依赖发布审计。

新增测试素材由 `scripts/generate-format-fixtures.py` 使用固定 Pillow 12.0.0 生成，记录底层JPEG/WebP库版本、SHA256与来源；没有使用用户下载目录或私人照片。Pillow仅是开发/CI独立验证工具，不作为App运行依赖。
