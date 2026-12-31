# VisualCleanup

Cross-platform desktop application (**macOS, Windows, Linux**) for recursively scanning folders—phone backups, `DCIM` exports, SD cards, iCloud/Google Takeout archives, and WhatsApp/Telegram folders—to find, inspect, and safely clean up duplicate **files, photos, and videos**.

## Highlights

- **3-Tier Duplicate Detection & Tagging**
  - **Exact Duplicates (`Exact`):** Fast 3-stage funnel (file size → 48 KB partial BLAKE3 → full BLAKE3) with zero false positives and SQLite fingerprint caching.
  - **Compressed Copies (`Compressed`):** Combines EXIF-oriented `pHash` + `dHash` (BK-Tree) for photos and 5-keyframe matching for videos with **SSIM structural verification** plus resolution, bitrate, size, format, and EXIF-stripping deltas—accurately tagging WhatsApp/Messenger/re-encoded copies while preventing burst shots from false positives.
  - **Similar & Bursts (`Similar`):** Groups near-duplicate variations separately for safe side-by-side review with a live similarity slider.
- **Calm Studio UI**
  - 3-pane adaptive workspace (Smart Buckets sidebar, virtualized media cards for photos/videos, automatic sticky-header table for documents/other files, and collapsible contextual Inspector).
  - Full-screen **`Spacebar` Comparison Modal** with synchronized pan/zoom loupe (`1×–8×`), **Split Curtain Wipe** (`W`) for checking compression artifacts, and synchronized dual video playback.
- **Zero-Regret Safety**
  - **Smart Original Lock** prioritizes highest resolution, intact EXIF, and Camera/DCIM folders.
  - **Last-Copy Protection** prevents accidentally deleting 100% of copies in a group.
  - **Pre-Delete Verification** skips files modified externally after scanning.
  - **OS Trash**, **Reversible Quarantine (One-Click Restore)**, and opt-in **Permanent Delete**, plus CSV/JSON audit log export and Apple Live Photo `.MOV` pairing.

## Development

### Prerequisites

- **Node.js** 20+ & **pnpm**
- **Rust** toolchain (`cargo` / `rustc`)
- **FFmpeg & FFprobe** (recommended for video similarity, thumbnails, and `.HEIC`/`.DNG` support; auto-detected from bundled sidecar, Homebrew, or `PATH`)

### Run in Development Mode

```sh
pnpm install
pnpm tauri dev
```

### Build Cross-Platform Production Installers

```sh
# macOS / cross-platform (passes CI=true so Tauri skips Finder AppleScript automation)
pnpm tauri:build

# Or use the standalone hdiutil DMG script on macOS
pnpm build:dmg
```

#### Automated Windows `.exe`, macOS `.dmg` & Linux Builds (GitHub Actions)
Push this repo to GitHub and either:
- Open the **Actions** tab → **Build Cross-Platform Installers** → **Run workflow** to download `VisualCleanup-windows-x64` (NSIS `.exe` installer, `.msi`, and portable `visual-cleanup.exe`), `VisualCleanup-macos-arm64` (`.dmg`), and `VisualCleanup-linux-x64` (`.deb` / `.AppImage`) directly from Artifacts; or
- Push a version tag (e.g., `git tag v0.1.0 && git push origin v0.1.0`) to create a draft GitHub Release with all installers attached.

### Run Backend Tests

```sh
cargo test --manifest-path src-tauri/Cargo.toml
```

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Space` | Open full-screen side-by-side Comparison Inspector |
| `W` | Toggle Split Curtain Wipe mode inside Comparison Inspector |
| `D` | Toggle Delete / Keep on candidate inside Comparison Inspector |
| `←` / `→` | Cycle through candidate copies inside Comparison Inspector |
| `1` – `9` | Toggle copy `#1`–`#9` in the focused group |
| `I` | Toggle right Metadata Inspector panel |
| `Cmd/Ctrl + Z` | Undo last selection change |
