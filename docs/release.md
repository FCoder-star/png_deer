# 内部打包与正式发布

## 内部构建

CI 运行 macOS ARM64 和 Windows x64 构建，并上传内部 artifact，不创建 GitHub Release。自动化成功仍需下载实际产物做安装验证。Windows runner 能构建安装器不表示本机已经验证 Windows。

当前 Tauri 配置采用 `webviewInstallMode.type = "offlineInstaller"`。这是构建配置，仍需验证实际安装包包含所需运行时并能在离线干净环境安装；构建环境本身需要联网获取运行时。

```sh
npm ci
cargo test --workspace --locked
npm run build
# 在 macOS 执行
npm run tauri -- build --bundles app
# 在 Windows 执行
npm run tauri -- build --bundles nsis
```

## 正式发布门槛

- [ ] 确定正式应用名称、发布主体、bundle identifier 和品牌授权。
- [ ] 固定应用版本、源码提交和上游核心 SHA，提交锁文件。
- [ ] macOS 使用发布证书签名、公证并验证 stapling / Gatekeeper。
- [ ] Windows 使用发布主体证书签名，验证实际安装器和可执行文件。
- [ ] Windows 运行时分发策略明确；若宣称离线安装，必须在无 WebView2 的离线干净系统完成安装运行。
- [ ] 在无 Node/Rust 开发环境的系统中完成安装、压缩、预览、退出及卸载。
- [ ] 验证升级不会修改用户原图或输出目录。
- [ ] 保留许可证、第三方 notices、已知问题和兼容矩阵。
- [ ] 生成 SHA-256，记录安装包版本及对应验收证据。
- [ ] 检查包内无私人素材、开发路径、凭证和测试输出。
- [ ] 公开发布单独执行；开发实现授权不自动代表可公开发布。

缺少签名证书时，交付物标为“未签名内部测试版”，不以引导用户绕过系统安全提示替代签名验收。

