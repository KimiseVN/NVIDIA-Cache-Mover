# NVIDIA Cache Mover

**EN** · [Tiếng Việt](#tiếng-việt)

Move the huge NVIDIA shader / DLSS caches off your system drive (C:) to another drive — **without breaking any app**, including apps you install later. A small native Windows GUI written in Rust.

![NVIDIA Cache Mover demo](docs/demo.gif)

## Why

NVIDIA drivers and games keep growing caches under `%LOCALAPPDATA%` and `ProgramData` (`DXCache`, `GLCache`, DLSS models…). On a heavy gaming PC that is easily **tens of GB** on C:. Deleting them only makes them grow back, and changing each app's settings is not possible.

## How it works

For each cache folder the app:

1. **Copies** it to your chosen drive (parallel, resumable, with progress).
2. **Verifies** every file (size + timestamp).
3. Renames the original to `<name>.cm_old` and creates an **NTFS directory junction** at the *original path* pointing to the new location.

Because the original path never changes, every app — present or installed in the future — transparently reads/writes the new drive. Once you have tested that everything works, you can **delete the old copy** on C: to reclaim the space, or **roll back** at any time.

## Features

- **Detects** the NVIDIA caches present on your PC: `DXCache`, `GLCache`, `ComputeCache`, `D3DSCache`, `NGX (DLSS)`, legacy `NV_Cache`, driver `Downloader` and the extracted `C:\NVIDIA` folder.
- **"Admin required" badge** on every folder that needs Administrator rights (e.g. `NGX`, `Downloader`, `NV_Cache` under `ProgramData`); those are locked until the app runs elevated.
- **Per-folder status** shown on each card: Not moved · Moved · Destination unreachable · Source missing · Waiting for restart.
- **Progress bar on top** with bytes, files, speed and ETA, plus a live log.
- **Drive picker** with free/total space; checks there is enough room (+1 GB margin) and that the target is on a different drive.
- **Safe delete of the old cache** — only enabled once the junction works; before deleting it checks for files that exist only in the old copy and offers **Retry copy**.
- **Roll back to C:** copies data back (reusing the old copy so only changes are copied), removes the junction and cleans the destination.
- **Locked files handled**: files held by other processes are skipped and reported, never corrupting the move; the original folder stays intact on any failure (automatic rollback).
- **Finish on restart**: for folders Windows will not let you rename while logged in (e.g. `DXCache` held by `explorer`/G HUB), the data is pre-copied and the swap is completed at the earliest boot stage by a one-shot SYSTEM task. *(Restart, don't "Shut down", if Fast Startup is on.)*
- **Bilingual UI: English / Tiếng Việt** (switch at the top right, default English).
- Responsive layout, Windows DPI scaling, keyboard-focusable controls.
- Idempotent & stateless: status is derived from the file system, so you can close and reopen the app at any time.

| Vietnamese UI | Not running as Administrator |
|---|---|
| ![VI](docs/screenshots/main-vi.png) | ![No admin](docs/screenshots/no-admin.png) |

![Delete confirmation](docs/screenshots/delete-dialog.png)

*(Screenshots use demo data; the app never touches real files in that mode.)*

## Download & first run

1. Download **NVIDIA Cache Mover.exe** (or the zip) from the [latest release](https://github.com/KimiseVN/NVIDIA-Cache-Mover/releases/latest). It is a single portable file — no installer.
2. *(Optional)* verify it against `SHA256.txt` in the release:
   ```powershell
   Get-FileHash .\NVIDIA-Cache-Mover.exe -Algorithm SHA256
   ```
3. Run it. For the `ProgramData` folders (marked **Admin required**) press **Run as Administrator** in the app.

> **Windows SmartScreen warning?** The exe is not code-signed yet (certificates are paid), so Windows may show *"Windows protected your PC"* on first run. Click **More info → Run anyway**. The tool is fully open source — you can read every line in this repo or build it yourself (see below). It contains no network code, and it only touches the NVIDIA cache folders listed above.

## Requirements

- Windows 10 / 11, NTFS on both drives (junctions need NTFS).
- Destination must be a **fixed local drive** different from the source.
- Administrator rights for the system-wide folders under `ProgramData` (NGX, Downloader, …) and for *Finish on restart*. The app shows a **Run as Administrator** button when needed.

## Build

```powershell
cargo build --release          # target\release\nvidia_cache_mover.exe
cargo test                     # unit tests for the core logic
```

Requires the Rust toolchain (MSVC). The exe icon is embedded by `build.rs` (needs the Windows SDK `rc.exe`).

## Safety notes

- Nothing is deleted automatically. Deleting the old copy is an explicit, confirmed action.
- Caches are regenerable data; at worst a game recompiles its shaders once.
- Do not move the destination folder manually while the junction exists. Use **Roll back to C:** first.

## Project layout

| Path | Purpose |
|---|---|
| `src/core.rs` | Copy / verify / junction / delete / restore / boot-time swap logic (+ unit tests) |
| `src/ui.rs` | Theme and custom egui components |
| `src/i18n.rs` | EN/VI translation of core messages |
| `src/main.rs` | Application state and screens |

Built with [egui/eframe](https://github.com/emilk/egui).

---

## Tiếng Việt

Chuyển toàn bộ cache NVIDIA (shader, DLSS…) từ ổ C sang ổ khác **mà mọi ứng dụng vẫn chạy bình thường**, kể cả ứng dụng cài sau này. Ứng dụng Windows viết bằng Rust, giao diện gọn, có song ngữ **EN / VI**.

![Giao diện tiếng Việt](docs/screenshots/main-vi.png)

### Tác dụng

Driver và game NVIDIA tạo ra cache rất lớn (`DXCache`, `GLCache`, model DLSS…), thường **hàng chục GB** trên ổ C. Xoá đi thì cache lại phình ra, còn đổi cấu hình từng ứng dụng thì không thể. Công cụ này giải phóng ổ C bằng cách đưa dữ liệu sang ổ khác nhưng **giữ nguyên đường dẫn gốc**.

### Cách hoạt động

1. **Sao chép** thư mục cache sang ổ đích (song song, có thể chạy lại, có tiến trình).
2. **Kiểm tra** từng file (kích thước + thời gian sửa).
3. Đổi tên thư mục gốc thành `<tên>.cm_old` và tạo **NTFS junction** tại đường dẫn gốc trỏ sang ổ đích.

Vì đường dẫn không đổi nên mọi ứng dụng tự động dùng ổ đích. Sau khi đã thử và thấy ổn, bạn **xoá bản cũ trên ổ C** để lấy lại dung lượng, hoặc **Hoàn tác** bất cứ lúc nào.

### Tính năng

- Tự phát hiện cache NVIDIA: `DXCache`, `GLCache`, `ComputeCache`, `D3DSCache`, `NGX (DLSS)`, `NV_Cache` cũ, `Downloader`, `C:\NVIDIA`.
- Thẻ **"Cần quyền Admin"** trên các thư mục cần quyền Administrator (vd. `NGX`, `Downloader`, `NV_Cache` trong `ProgramData`).
- Trạng thái từng thư mục: Chưa di chuyển · Đã chuyển · Đích không truy cập được · Không còn thư mục gốc · Chờ khởi động lại.
- Thanh tiến trình trên cùng: dung lượng, số file, tốc độ, thời gian còn lại, log trực tiếp.
- Chọn ổ đích kèm dung lượng trống; kiểm tra đủ chỗ và khác ổ với nguồn.
- Xoá cache cũ an toàn: chỉ bật khi liên kết hoạt động; trước khi xoá kiểm tra file chỉ có ở bản cũ và cho phép **Thử chép lại**.
- **Hoàn tác về ổ C** (tận dụng bản cũ nên chỉ chép phần thay đổi).
- Xử lý file bị khoá: bỏ qua và báo cáo; lỗi ở bước nào cũng tự khôi phục, thư mục gốc không bị hỏng.
- **Hoàn tất khi khởi động lại** cho thư mục Windows không cho đổi tên khi đang đăng nhập (vd. `DXCache`): chép sẵn, rồi hoàn tất ở giai đoạn boot sớm nhất. *(Hãy Restart, không dùng Shut down nếu bật Fast Startup.)*
- Giao diện co giãn, hỗ trợ DPI scaling của Windows.

### Tải về & chạy lần đầu

Tải **NVIDIA Cache Mover.exe** (hoặc file zip) ở [bản phát hành mới nhất](https://github.com/KimiseVN/NVIDIA-Cache-Mover/releases/latest) — 1 file chạy ngay, không cần cài đặt. Nếu Windows SmartScreen hiện *"Windows protected your PC"* (do exe chưa ký số), chọn **More info → Run anyway**. Mã nguồn mở hoàn toàn, bạn có thể tự đọc hoặc tự build.

### Yêu cầu

Windows 10/11, ổ NTFS, ổ đích là ổ cứng cố định khác ổ nguồn. Các thư mục trong `ProgramData` và chức năng *Hoàn tất khi khởi động lại* cần quyền Administrator (app có nút **Chạy lại với quyền Admin**).

### Build

```powershell
cargo build --release
cargo test
```

## Support / Donate

If this tool freed up your system drive, you can support its development:

[![Support me on Ko-fi](https://img.shields.io/badge/Ko--fi-Support%20me-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/akim86)

**Ủng hộ tác giả (Donate):** nếu công cụ hữu ích với bạn, bạn có thể ủng hộ qua [ko-fi.com/akim86](https://ko-fi.com/akim86). Cảm ơn bạn!

## License

[MIT](LICENSE)
