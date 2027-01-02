<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" alt="DayNote" width="96" height="96" />
</p>

<h1 align="center">DayNote</h1>

<p align="center">
  Lightweight, quiet, local-first Markdown sticky notes that live right on your desktop
</p>

<p align="center">
  <strong>English</strong> | <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9P3XSNWM5Q2J">
    <img src="https://img.shields.io/badge/Microsoft%20Store-DayNote%20Markdown-0078D4?logo=windows" alt="Microsoft Store" />
  </a>
  <a href="https://github.com/daybreakerx/DayNote/releases/latest">
    <img src="https://img.shields.io/github/v/release/daybreakerx/DayNote?label=Latest%20Release&color=E8844E" alt="Latest Release" />
  </a>
  <img src="https://img.shields.io/badge/Platform-Windows%2010%2F11-23201A" alt="Windows" />
  <img src="https://img.shields.io/badge/Storage-Local%20Markdown-7A725A" alt="Local Markdown" />
  <img src="https://img.shields.io/badge/Sync-Optional%20Cloud%20%26%20MCP-E8844E" alt="Optional Cloud and MCP" />
</p>

---

**DayNote** is a **local-first** desktop Markdown sticky notes app designed for fast, frictionless capture:

- **100% Free & Offline by Default**: No account or sign-in required. Every note is a clean floating desktop sticker saved as a standard `.md` file in your local folder—natively compatible with Obsidian and Git.
- **Optional DayNote Cloud**: Sign in whenever you want incremental multi-device cloud sync, the **Web / PWA workspace** ([Global](https://note-global.daybreaker.cn) / [China Mainland](https://note.daybreaker.cn)), and personal **AI MCP (OAuth 2.1)** integration.

<p align="center">
  <img src="docs/screenshots/desktop-notes-en.png" alt="DayNote floating Markdown sticky notes with Obsidian-style live preview" width="100%" />
</p>

## Highlights

### 1. Floating Multi-Window & Dynamic Tabs
- Every note is a frameless floating window with free dragging, resizing, **always-on-top** pinning, and remembered position; new notes automatically place themselves in open desktop space with title focus.
- **Multi-Tab Windows**: Drag any note onto another window's top bar to merge them into tabs, or click `+` to open a new tab in place. Top tabs dynamically allocate width based on window size, tucking overflow notes into a `+N` popover menu with drag-to-reorder and drag-out splitting.
- The filename stays visible in the header—**double-click the title (or press `F2`) to rename inline**. Switch between **6 gentle color themes** (Cream, Blush, Mint, Sky, Lavender, and dark Graphite), open **Settings**, or delete via the `...` menu, and hide any note with `×`.
- **Double-click empty header space or click the collapse button** to roll a note up into a slim title bar.

### 2. Dual-Mode Edge Docking & Temporary Lock
- Drag a note to the **left, right, or top screen edge** (or click the dock button) to snap it in place: it tucks away when the pointer leaves, glides open on hover, and stays open while you type.
- **Two Dock Styles**: Choose between **Edge Strip** and compact **Bookmark Tab** in *Settings → Edge Dock*, with live sliders for strip thickness and handle length. Multiple notes on the same edge stagger automatically without overlapping.
- Click the header **lock icon** while docked to keep a note temporarily expanded in place; click again to resume auto-hiding.

### 3. Obsidian-Style Live Preview & Quick Reference
- **Live Preview Editing**: Renders formatted headings, bold, italic, strikethrough, `==highlights==`, inline code, blockquotes, interactive `- [ ]` task lists, and links while revealing raw Markdown syntax wherever your cursor lands. Supports **heading folding** (click `▾` in the gutter) and quick task creation by typing `[] ` or `【】 ` at the start of a line.
- **Floating Syntax & Shortcut Reference**: Press `Ctrl + Alt + /` globally (or `Ctrl + /` inside a note) to open a searchable cheat sheet of all Markdown syntax and shortcuts—click any syntax row to insert it directly.
- **YAML Frontmatter Property Cards**: Displays leading `---` frontmatter as Obsidian-style property cards (key-value fields, tag pills, booleans, and wikilinks); click to edit raw YAML.
- **Obsidian Wikilinks**: Supports `[[Target]]`, `[[Target|Alias]]`, and `[[Target#Heading]]` live rendering plus `[[` autocomplete; click a link to open the target note or create it on the fly.
- **Clipboard Image Paste**: Press `Ctrl + V` to paste screenshots or images directly into `assets/` with inline rounded previews, alongside `![[image.png]]` embed syntax.

### 4. Pure Local Markdown, Standalone Document Mode & Image Cleanup
- Runs offline locally by default with instant auto-save—your notes stay in plain files under your full control.
- Each note maps directly to a standard `.md` file with custom filenames and YAML Frontmatter; window coordinates, colors, tab groups, and hidden states live separately in `.daynote/meta.json`.
- Renaming `.md` files in File Explorer or Obsidian automatically keeps their window style and placement in sync.
- Point DayNote to any local folder (such as an Obsidian vault, OneDrive, or local sync folder) in Settings, with options to migrate existing notes or open the target folder directly.
- **Standalone Markdown Document Window**: Double-click any `.md` / `.markdown` file to open it in a lightweight standalone window with a collapsible TOC sidebar, Edit/Read mode switching, quick font zoom, draggable find & replace bar (`Ctrl + F` / `Ctrl + H`), remembered scroll position, and external change notifications. Standalone documents stay separate from desktop sticky notes and are excluded from cloud sync; you can set DayNote as the default `.md` handler with a dedicated `.md` file icon under *Settings → General*.
- **Unreferenced Image Cleanup**: Scan your notes folder under *Settings → General* to clean up unused images in `assets/` in one click—removed files go to the system Recycle Bin and can be restored anytime.

### 5. Optional DayNote Cloud: Sync, In-App Upgrade & AI MCP
- **Incremental Cloud Sync**: Sign in via secure system-browser PKCE authorization under *Settings → Account* to sync top-level `.md` notes and 1 GB cloud image storage (automatic WebP compression & deduplication, with a 7-day Pro trial for new accounts), complete with local avatar caching, offline conflict-copy protection, and third-party cloud drive folder preflight warnings.
- **In-App Pro Billing**: View live plans, quotas, and upgrade right inside *Settings → Account*—China Mainland supports in-app Alipay QR checkout with automatic activation, Global supports Creem checkout with automatic focus refresh, and both regions support redemption codes.
- **Dual-Region Web / PWA Workspace**: Read and edit the same notes from any desktop or mobile browser, or install as a standalone PWA:
  - Global Edition: [https://note-global.daybreaker.cn](https://note-global.daybreaker.cn) (email, Google / GitHub sign-in & USD billing)
  - China Mainland Edition: [https://note.daybreaker.cn](https://note.daybreaker.cn) (email OTP sign-in & Alipay CNY billing)
- **Personal Cloud AI MCP (OAuth 2.1)**: Enable the Cloud MCP gateway under *Settings → MCP* to connect your notes securely to **ChatGPT, Claude, Gemini, Cursor, WorkBuddy**, and other MCP clients, with per-note AI visibility toggles right on your desktop.

<p align="center">
  <img src="docs/screenshots/cloud-web-workbench-en.png" alt="DayNote Cloud Web and PWA warm-paper workbench" width="100%" />
</p>

### 6. Full English & Chinese UI, Tray Hub & Built-in Updates
- **Bilingual Interface (`English / 中文`)**: Follows your system language by default and can be switched anytime in *Settings → General*.
- **Warm-Paper Tray Control Center**: Right-click the system tray icon to create, show, or hide notes and browse all desktop, docked, and hidden notes with hover preview cards.
- **Structured Settings**: Clean sidebar navigation for **Account**, **MCP**, **General** (notes folder & image cleanup, default Markdown handler, launch at startup, language), **Notes & Tabs** (default color, `+` button behavior, dynamic tabs), **Edge Dock**, **Shortcuts**, and **About** (live update status, auto-check and background download toggles).
- **Smart In-App Updater**: Silently polls every 6 hours, nudges at most once per version on startup, sleep wake, or network recovery, supports background downloading with one-click restart when ready, version skipping, and automatic locale matching for bilingual release notes.

---

## Download & Install (Windows)

### Option 1: Microsoft Store (Recommended)
- Install from [**Microsoft Store — DayNote Markdown**](https://apps.microsoft.com/detail/9P3XSNWM5Q2J) for one-click setup and automatic Store updates.

### Option 2: GitHub Releases (NSIS Installer)
1. Download the latest Windows NSIS installer (`DayNote_x.x.x_x64-setup.exe`) from [**GitHub Releases**](https://github.com/daybreakerx/DayNote/releases/latest). The installer automatically matches English or Simplified Chinese based on your Windows language.
2. Double-click the installer and follow the setup wizard.
   > If Windows SmartScreen shows "Windows protected your PC" on first run, click **More info → Run anyway**.

### Option 3: WinGet
```powershell
winget install Daybreaker.DayNote
```

### Option 4: Scoop
```powershell
scoop bucket add daynote https://github.com/daybreakerx/DayNote
scoop install daynote/daynote
```

### Updating DayNote

- **Automatic Checks & Background Download**: DayNote silently checks for updates every 6 hours and surfaces a lightweight update card at most once per version on startup, sleep wake, or network recovery. You can toggle **Automatically check for updates** and **Download updates in background** anytime under *Settings → About*.
- **Manual Check & Two-Stage Install**: Right-click the **DayNote tray icon** → choose **Check for Updates** (or view live status in *Settings → About*), click **Download Update** (you can close the window while it continues in the background), and click **Restart & Install** once ready—or choose **Skip This Version**.

---

## Shortcuts Overview

| Action | Shortcut / Gesture |
| --- | --- |
| New note / tab | `Ctrl + Alt + N` (global), `Ctrl + T` (new tab in current window), or click `+` |
| Switch / hide current tab | `Ctrl + Tab` / `Ctrl + 1–9` to switch, `Ctrl + W` to hide current tab |
| Merge or split tabs | Drag a note or tab onto another header to merge; drag out to split |
| Markdown & shortcuts reference | `Ctrl + Alt + /` (global, customizable) or `Ctrl + /` inside a note |
| Show / restore all notes | `Ctrl + Alt + S` (customizable) or left-click the tray icon |
| Hide current / all notes | Click `×` / right-click tray → Hide All Notes (customizable shortcut) |
| Rename note file | Double-click header filename or press `F2`, then press Enter |
| Collapse / expand note | Double-click empty header space or click the collapse icon |
| Dock to edge / temporary lock | Drag to left / right / top edge or click dock icon; click lock icon to stay expanded |
| Switch theme / delete note | Click `...` menu in header (delete requires confirmation) |
| Wikilink autocomplete & jump | Type `[[` for suggestions; click rendered link to open or create note |
| Paste clipboard image | Press `Ctrl + V` inside a note |
| Find & replace in standalone document | Press `Ctrl + F` to find, `Ctrl + H` to replace in a standalone document window |
| Tray preview / Settings / Updates / Quit | Right-click the system tray icon |

---

## Data & Privacy

- **Default Windows Folder**: `%APPDATA%\com.daybreaker.daynote\notes\` (pasted images in `assets/`, window metadata in `.daynote/meta.json`).
- **Custom Folder**: Pick any folder in *Settings → General → Notes folder*, or set the `DAYNOTE_DIR` environment variable.
- **Privacy Commitment**: Runs locally offline with zero cloud sync or account requests when signed out. Sends opt-out anonymous usage and crash diagnostics (never note content, paths, or account identifiers) which can be disabled anytime under *Settings → General → Privacy & Diagnostics*. If you opt in to DayNote Cloud sync, synced data is governed by the DayNote Cloud Privacy Policy. See [PRIVACY.md](PRIVACY.md) for details.

---

<details>
<summary><strong>Developer Guide (Build from Source)</strong></summary>

DayNote is built with **Tauri v2 + React 19 + TypeScript + CodeMirror 6 + Rust**, with its GUI-free Markdown storage core in `crates/daynote-core`.

```bash
# Install dependencies
pnpm install --frozen-lockfile

# Local desktop dev preview (isolated in .daynote-dev/)
pnpm tauri dev
# On Windows, you can also run start.cmd (use start.cmd --clean or pnpm dev:clean to reset dev data)

# Typecheck, test, and build
pnpm typecheck && pnpm test && pnpm build
cargo check --workspace
cargo test --workspace
```

Sync version across `package.json`, `src-tauri/tauri.conf.json`, and `src-tauri/Cargo.toml`: `pnpm bump <x.y.z>`.

</details>

## License & Anti-Crawling Notice

This project is licensed under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE) (SPDX: `LicenseRef-MITNC-1.0`), granting standard MIT permissions to everyone except Anthropic, PBC, its affiliates, and its automated crawlers or training pipelines.

- **No Anthropic / Claude Automated Crawling or Training**: Automated crawling, scraping, indexing, or model training by Anthropic crawlers (`ClaudeBot`, `Claude-SearchBot`, `anthropic-ai`, `Claude-Web`) is explicitly prohibited.
- **Normal End-User MCP Access Unaffected**: Independent end users (including international users) may freely use DayNote and connect their chosen AI clients—including user-authorized Claude MCP connections—to access their own DayNote Cloud data.
