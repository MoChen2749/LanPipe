# 贡献指南

LanPipe 使用 `master` / `dev` 双分支模型。所有改动先进入 `dev`，验证通过后再合并到 `master`。

## 分支模型

| 分支 | 用途 | 规则 |
|---|---|---|
| `master` | 稳定发布分支 | 只接受来自 `dev` 的合并；每次合并打 tag（`v0.1.1`）并触发 Release |
| `dev` | 日常集成分支 | 功能与修复先合到这里；CI 必须全绿 |
| `feat/<name>` `fix/<name>` | 短生命周期分支 | 从 `dev` 切出，完成后 PR 回 `dev` |

流程：

```text
feat/xxx ──PR──> dev ──回归通过──> main ──tag vX.Y.Z──> GitHub Release
```

## 提交规范

使用 Conventional Commits（中文描述可以）：

```text
feat(net): 支持 8 条并发流的自适应调度
fix(ui): 修复下拉浮层层级被卡片遮挡
docs(protocol): 补充 Resync 帧字段
chore: 清理测试截图
```

常用类型：`feat`、`fix`、`docs`、`refactor`、`perf`、`test`、`build`、`ci`、`chore`。

## 合并前检查

本地必须全部通过（CI 会重复执行）：

```powershell
npm run build
node tools/check-i18n.mjs
cargo test --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
```

注意：

- 前端改动必须先 `npm run build` 再 `cargo build`，因为 `dist/` 会被嵌入 exe。
- i18n 只允许 `t("key")`，`tools/check-i18n.mjs` 的 `missing` 必须为 0。
- 不要提交 `dist/`、`target/`、`.keys/`、安装包产物与测试截图。

## 清理

构建缓存与临时残留不提交，定期清理可保持工作区干净；提交前先跑一次检查：

```powershell
# 提交前检查：发现未被 .gitignore 覆盖的临时/缓存文件时列出并非零退出
powershell -ExecutionPolicy Bypass -File tools\clean-check.ps1

# 只演练：列出将要删除的构建缓存（不实际删除）
powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -DryRun

# 清理轻量构建缓存（Vite 缓存、tools\__pycache__、gen\schemas；默认行为，不动 target/）
powershell -ExecutionPolicy Bypass -File tools\clean.ps1

# 清理全部构建缓存（target/、dist/、Android 构建状态等大目录；会删依赖编译缓存）
powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -All

# 清理临时残留：根目录 *.log、未跟踪的 *.bak/*.orig、docs 下临时图、空标题目录
powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -Stale

# 清空 artifacts\ 下的打包产物（保留 artifacts\ 目录本身）
powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -Artifacts
```

- 脚本不会删除 `.git`、源码、锁文件（`Cargo.lock` / `package-lock.json`）、`.keys\`，也不删除 `artifacts\` 目录本身。
- `-All` 会删除 `target\` 等大目录，执行前先确认没有 `cargo` / `tauri` 构建在进行；只查看范围可先 `-All -DryRun`。
- 正式截图（`docs/screenshots`、`docs/ui`）必须保留；只有 `_*.png` 这类临时图会被 `-Stale` 清理。
- `-Stale` 不删除被 git 跟踪的文件；已跟踪的日志/备份需要手动 `git rm`，并确认 `.gitignore` 已覆盖同类文件。

## 代码约定

- 单一文件不超过 300 行（前端视图/组件）；超出就拆分模块。
- Rust：错误用 `Result<_, String>` 返回给前端；命令注册在 `generate_handler!` 且与 `src/api/tauri.ts` 同步。
- 协议字段变更必须同步 `docs/PROTOCOL-LP1.md`，并说明兼容策略（`#[serde(default)]` / 版本号）。
- 视觉与交互遵循 `docs/UI-DESIGN.md`；材质分层见 `AGENT.md` §16.7。

## 发布

```powershell
# 1. 更新版本号（tauri.conf.json 与 Cargo.toml workspace）
# 2. 全量验证
npm run build; cargo test --workspace; cargo clippy --workspace --all-targets -- -D warnings
# 3. 打包（CI 也会做）
powershell -NoProfile -ExecutionPolicy Bypass -File tools/package.ps1
# 4. 合并到 master 并打 tag
git checkout master; git merge --no-ff dev; git tag -a v0.1.1 -m "LanPipe 0.1.1"; git push origin master --tags
```

Release 工作流会校验 tag 与 `apps/desktop/src-tauri/tauri.conf.json` 的 `version` 一致、校验两个签名 Secret 存在，再构建 MSI、便携版，签名并生成 `latest.json`，上传到 GitHub Release。

打 tag 前必须先改版本号（`tauri.conf.json` + workspace `Cargo.toml`），否则工作流会在第一步失败。

## 报告问题

请附：Windows/Linux 版本、`诊断` 页导出的信息（`复制诊断信息`）、复现步骤、期望与实际结果。

提交与推送前清理（人类与 AI 一致）：

```powershell
# 启用 pre-push 钩子（每份 clone 一次）：推送前自动跑 clean-check，有临时文件会阻止推送
git config core.hooksPath .githooks

# 提交/推送前手动检查；需要清临时残留时再跑 -Stale（不删构建缓存）
powershell -ExecutionPolicy Bypass -File tools\clean-check.ps1
powershell -ExecutionPolicy Bypass -File tools\clean.ps1 -Stale
```

Windows 脚本编码：`.ps1` / `.bat` 统一保存为 **ANSI（GBK）+ CRLF、无 BOM**（PowerShell 5.1 与 cmd 按本地 ANSI 解析；BOM 会破坏 `cmd` 批处理与部分旧工具）。`.sh` / `.yml` / `.json` / `.ts` 等仍使用 LF。