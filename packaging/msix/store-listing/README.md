# Microsoft Store 文案与截图同步目录

本目录用于按需维护 Microsoft Store（App ID: `9P3XSNWM5Q2J`）的中英文（`zh-cn` / `en-us`）商店页文案与截图素材，配合 `.github/workflows/sync-msstore-listing.yml` 手动触发同步（不会自动随日常 `push` 或发版执行，也不需要重新构建 `.msix`）。

## 目录结构

```text
packaging/msix/store-listing/
├── listing.json          # 中英文商店文案与截图清单配置
├── screenshots/
│   ├── zh-cn/            # 简体中文商店截图（PNG/JPG）
│   └── en-us/            # 英文商店截图（PNG/JPG）
└── README.md
```

## 首次使用：从线上导出当前文案作为底稿

在首次修改并同步文案前，建议先导出 Partner Center 线上当前文案覆盖 `listing.json`：

- **方式 A（推荐，无需本地配置密钥）**：在 GitHub Actions 中手动运行 **Sync Microsoft Store Listing (Manual)**，将 `action` 选为 `pull-baseline`，运行结束后下载 Artifact `msstore-listing-baseline` 中的 `listing.json` 覆盖本目录文件并提交。
- **方式 B（本地命令行）**：在终端配置环境变量 `MSSTORE_TENANT_ID`、`MSSTORE_CLIENT_ID`、`MSSTORE_CLIENT_SECRET` 后执行：
  ```bash
  node scripts/msstore-sync.mjs pull
  ```

> 说明：Microsoft Store Submission API 仅返回线上已上传截图的元数据（保存在 `_onlineScreenshotsReference` 字段供参考），不提供截图原图下载；如需同步截图，请将图片放入 `screenshots/<locale>/` 并在 `listing.json` 的 `screenshots` 数组中登记。

## 配置截图与同步

在 `listing.json` 对应语言的 `screenshots` 数组中登记相对路径（相对于 `packaging/msix/store-listing/`）：

```json
"screenshots": [
  { "file": "screenshots/zh-cn/01-desktop.png", "description": "多浮窗自由贴纸与贴边隐藏" },
  { "file": "screenshots/zh-cn/02-editor.png", "description": "Markdown 实时预览编辑器" }
]
```

然后在 GitHub Actions 手动运行 **Sync Microsoft Store Listing (Manual)**：
- `action`: `sync`
- `sync_text`: 是否同步文案（`description`、`shortDescription`、`features`、`keywords`、`notesForCertification`，以及非空 `releaseNotes`）
- `sync_screenshots`: 是否同步截图（仅替换配置了非空 `screenshots` 数组的语言；未配置截图的语言会保留线上现有截图；图标/Logo 等非 `Screenshot` 资产不受影响）
- `draft_only`: 默认 `true`，只创建草稿供在 Partner Center 预览；确认无误后可改为 `false` 直接提交认证审核

## 注意事项

1. **单提交并发限制**：微软商店同一时间只允许存在一个待处理提交（草稿或审核中）。若当前已有待处理提交，`sync-msstore-listing.yml` 会主动报错退出，避免覆盖冲突。
2. **勿在网页端编辑 API 草稿**：通过 API 创建的草稿如在 Partner Center 网页后台手动修改过，后续 API 将无法继续更新或提交该草稿，需要直接在网页端提交或删除草稿后重跑。
3. **发版时自动覆盖草稿**：`publish-packages.yml` 中的 `msstore publish --noCommit` 会重建草稿并上传新版 `.msix`，请先完成文案/截图草稿审核后再发版，或在发版完成后再调整文案。
4. **字段长度上限**（脚本会在请求 API 前自动校验）：
   - `description`: ≤ 10,000 字符
   - `shortDescription`: ≤ 1,000 字符（建议 ≤ 270 字符以完整展示）
   - `releaseNotes`: ≤ 1,500 字符
   - `features`: ≤ 20 条，每条 ≤ 200 字符
   - `keywords`: ≤ 7 个词条，每条 ≤ 40 字符，总去重词数 ≤ 21
   - `notesForCertification`: ≤ 2,000 字符
