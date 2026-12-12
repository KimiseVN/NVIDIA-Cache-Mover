//! Logic cốt lõi: liệt kê cache NVIDIA, sao chép có tiến trình, tạo junction, xoá bản cũ.
//!
//! Cơ chế: sau khi sao chép sang ổ đích, thư mục gốc trên C được đổi tên thành
//! `<tên>.cm_old` và thay bằng một *directory junction* trỏ sang ổ đích. Vì đường dẫn
//! gốc không đổi nên mọi ứng dụng (kể cả ứng dụng cài sau này) tự động ghi vào ổ đích.

use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

pub const OLD_SUFFIX: &str = ".cm_old";
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
const COPY_THREADS: usize = 4;

// ───────────────────────── Danh sách thư mục cache ─────────────────────────

#[derive(Clone, Debug)]
pub struct Target {
    /// Tên thư mục con trong ổ đích (duy nhất).
    pub id: &'static str,
    pub label: &'static str,
    pub note: &'static str,
    pub path: PathBuf,
    pub needs_admin: bool,
}

impl Target {
    pub fn old_path(&self) -> PathBuf {
        self.old_slots().remove(0)
    }

    /// `.cm_old`, `.cm_old2` … — có thể có nhiều bản cũ nếu từng chuyển nhiều lần.
    pub fn old_slots(&self) -> Vec<PathBuf> {
        (1..=9)
            .map(|n| {
                let mut s = self.path.clone().into_os_string();
                s.push(if n == 1 { OLD_SUFFIX.to_string() } else { format!("{OLD_SUFFIX}{n}") });
                PathBuf::from(s)
            })
            .collect()
    }

    pub fn old_paths(&self) -> Vec<PathBuf> {
        self.old_slots().into_iter().filter(|p| fs::symlink_metadata(p).is_ok()).collect()
    }

    pub fn free_old_slot(&self) -> Option<PathBuf> {
        self.old_slots().into_iter().find(|p| fs::symlink_metadata(p).is_err())
    }
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).map(PathBuf::from)
}

/// Các thư mục cache NVIDIA đang tồn tại (hoặc đang có bản `.cm_old` chờ xoá).
pub fn known_targets() -> Vec<Target> {
    let local = env_path("LOCALAPPDATA");
    let roaming = env_path("APPDATA");
    let program_data = env_path("ProgramData");
    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());

    let mut all: Vec<Target> = Vec::new();
    let mut add = |id, label, note, path: Option<PathBuf>, admin| {
        if let Some(path) = path {
            all.push(Target { id, label, note, path, needs_admin: admin });
        }
    };
    add("DXCache", "DXCache", "Shader cache DirectX (game)", local.as_ref().map(|p| p.join("NVIDIA").join("DXCache")), false);
    add("GLCache", "GLCache", "Shader cache OpenGL / Vulkan", local.as_ref().map(|p| p.join("NVIDIA").join("GLCache")), false);
    add("ComputeCache", "ComputeCache", "Cache CUDA / compute", roaming.as_ref().map(|p| p.join("NVIDIA").join("ComputeCache")), false);
    add("NV_Cache_Local", "NV_Cache (người dùng)", "Cache cũ của driver", local.as_ref().map(|p| p.join("NVIDIA Corporation").join("NV_Cache")), false);
    add("D3DSCache", "D3DSCache", "Shader cache DirectX của Windows (GPU NVIDIA dùng chung)", local.as_ref().map(|p| p.join("D3DSCache")), false);
    add("NV_Cache_ProgramData", "NV_Cache (hệ thống)", "Cache cũ của driver", program_data.as_ref().map(|p| p.join("NVIDIA Corporation").join("NV_Cache")), true);
    add("NGX", "NGX (DLSS)", "Model DLSS / NGX đã tải", program_data.as_ref().map(|p| p.join("NVIDIA").join("NGX")), true);
    add("Downloader", "Downloader", "File cài driver đã tải", program_data.as_ref().map(|p| p.join("NVIDIA Corporation").join("Downloader")), true);
    add("NVIDIA_Extracted", "C:\\NVIDIA", "Driver đã giải nén khi cài", Some(PathBuf::from(format!("{sys_drive}\\NVIDIA"))), false);

    all.into_iter()
        .filter(|t| fs::symlink_metadata(&t.path).is_ok() || !t.old_paths().is_empty())
        .collect()
}

// ───────────────────────── Trạng thái ─────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// Thư mục thật trên ổ gốc, chưa di chuyển.
    NotMoved,
    /// Đã là junction trỏ tới `dest`; `dest_ok` = đích còn truy cập được.
    Moved { dest: PathBuf, dest_ok: bool },
    /// Không còn thư mục gốc (chỉ còn bản `.cm_old`) hoặc là liên kết không phải junction.
    Missing,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub link: Link,
    pub old_exists: bool,
}

pub fn is_reparse(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

pub fn status(t: &Target) -> Status {
    let old_exists = !t.old_paths().is_empty();
    let link = match fs::symlink_metadata(&t.path) {
        Err(_) => Link::Missing,
        Ok(m) if is_reparse(&m) => match junction::get_target(&t.path) {
            Ok(dest) => {
                let dest_ok = fs::read_dir(&dest).is_ok();
                Link::Moved { dest, dest_ok }
            }
            Err(_) => Link::Missing,
        },
        Ok(m) if m.is_dir() => Link::NotMoved,
        Ok(_) => Link::Missing,
    };
    Status { link, old_exists }
}

// ───────────────────────── Tiến trình dùng chung ─────────────────────────

#[derive(Default)]
pub struct Shared {
    pub cancel: AtomicBool,
    pub running: AtomicBool,
    /// Đặt true khi "Hoàn tất khi khởi động lại" đã đăng ký xong và xác nhận (có thể RESTART ngay).
    pub boot_ready: AtomicBool,
    pub bytes_done: AtomicU64,
    pub bytes_total: AtomicU64,
    pub files_done: AtomicU64,
    pub files_total: AtomicU64,
    pub stage: Mutex<String>,
    pub log: Mutex<Vec<String>>,
}

impl Shared {
    pub fn reset(&self) {
        self.cancel.store(false, Ordering::SeqCst);
        self.boot_ready.store(false, Ordering::SeqCst);
        for a in [&self.bytes_done, &self.bytes_total, &self.files_done, &self.files_total] {
            a.store(0, Ordering::SeqCst);
        }
        self.log.lock().unwrap().clear();
    }
    pub fn set_stage(&self, s: impl Into<String>) {
        *self.stage.lock().unwrap() = s.into();
    }
    pub fn log(&self, s: impl Into<String>) {
        self.log.lock().unwrap().push(s.into());
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

fn cancelled_err() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "Đã huỷ")
}

// ───────────────────────── Quét thư mục ─────────────────────────

pub struct FileEntry {
    pub rel: PathBuf,
    pub len: u64,
}

#[derive(Default)]
pub struct Listing {
    pub dirs: Vec<PathBuf>,
    pub files: Vec<FileEntry>,
}

impl Listing {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.len).sum()
    }
}

/// Liệt kê đệ quy, không đi theo reparse point (junction / symlink) bên trong.
pub fn list_tree(root: &Path, cancel: Option<&AtomicBool>) -> io::Result<Listing> {
    fn walk(root: &Path, rel: &Path, out: &mut Listing, cancel: Option<&AtomicBool>) -> io::Result<()> {
        for entry in fs::read_dir(root.join(rel))? {
            if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                return Err(cancelled_err());
            }
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            let meta = match entry.metadata() {
                Ok(m) => m,
                Err(_) => continue,
            };
            if is_reparse(&meta) {
                continue;
            }
            let child = rel.join(entry.file_name());
            if meta.is_dir() {
                out.dirs.push(child.clone());
                walk(root, &child, out, cancel)?;
            } else {
                out.files.push(FileEntry { rel: child, len: meta.len() });
            }
        }
        Ok(())
    }
    let mut out = Listing::default();
    walk(root, Path::new(""), &mut out, cancel)?;
    Ok(out)
}

// ───────────────────────── Sao chép ─────────────────────────

fn same_file(src: &Path, dst: &Path) -> bool {
    match (fs::metadata(src), fs::metadata(dst)) {
        (Ok(s), Ok(d)) => s.len() == d.len() && s.modified().ok() == d.modified().ok(),
        _ => false,
    }
}

/// Sao chép song song. File đã giống nhau (cùng size + mtime) được bỏ qua → chạy lại được (resume).
/// File không đọc được (đang bị khoá) được ghi vào `skipped` thay vì làm hỏng cả tiến trình.
fn copy_files(src: &Path, dst: &Path, files: &[FileEntry], sh: &Shared, skipped: &Mutex<Vec<PathBuf>>) -> io::Result<()> {
    let next = AtomicUsize::new(0);
    let fatal: Mutex<Option<io::Error>> = Mutex::new(None);

    thread::scope(|scope| {
        for _ in 0..COPY_THREADS {
            scope.spawn(|| loop {
                if sh.cancelled() || fatal.lock().unwrap().is_some() {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(f) = files.get(i) else { break };
                let (from, to) = (src.join(&f.rel), dst.join(&f.rel));

                if !same_file(&from, &to) {
                    if let Err(e) = fs::copy(&from, &to) {
                        match e.raw_os_error() {
                            // 32/33 = file đang bị tiến trình khác khoá, 5 = từ chối truy cập
                            Some(32) | Some(33) | Some(5) => {
                                sh.log(format!("Bỏ qua (đang bị khoá): {}", f.rel.display()));
                                skipped.lock().unwrap().push(f.rel.clone());
                            }
                            // ổ đích đầy, lỗi I/O… → dừng hẳn
                            _ => {
                                *fatal.lock().unwrap() = Some(io::Error::new(
                                    e.kind(),
                                    format!("{}: {e}", f.rel.display()),
                                ));
                                break;
                            }
                        }
                    }
                }
                sh.bytes_done.fetch_add(f.len, Ordering::Relaxed);
                sh.files_done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });

    if let Some(e) = fatal.into_inner().unwrap() {
        return Err(e);
    }
    if sh.cancelled() {
        return Err(cancelled_err());
    }
    Ok(())
}

pub fn dest_for(dest_root: &Path, t: &Target) -> PathBuf {
    dest_root.join(t.id)
}

/// Di chuyển một thư mục: copy → kiểm tra → đổi tên gốc thành `.cm_old` → tạo junction.
/// Nếu bất kỳ bước nào lỗi trước khi tạo junction, thư mục gốc được giữ nguyên.
fn migrate_one(t: &Target, dest_root: &Path, listing: &Listing, sh: &Shared, finalize: bool) -> io::Result<()> {
    let src = &t.path;
    let dst = dest_for(dest_root, t);

    sh.set_stage(format!("Đang sao chép {} …", t.label));
    fs::create_dir_all(&dst)?;
    for d in &listing.dirs {
        fs::create_dir_all(dst.join(d))?;
    }
    let skipped = Mutex::new(Vec::new());
    copy_files(src, &dst, &listing.files, sh, &skipped)?;

    // Lượt đồng bộ thứ hai: bắt các file mới/đổi trong lúc đang copy.
    sh.set_stage(format!("Đồng bộ thay đổi cuối {} …", t.label));
    let again = list_tree(src, Some(&sh.cancel))?;
    for d in &again.dirs {
        fs::create_dir_all(dst.join(d))?;
    }
    let delta: Vec<FileEntry> = again
        .files
        .into_iter()
        .filter(|f| !same_file(&src.join(&f.rel), &dst.join(&f.rel)))
        .collect();
    if !delta.is_empty() {
        let before = sh.bytes_total.load(Ordering::Relaxed);
        sh.bytes_total.store(before + delta.iter().map(|f| f.len).sum::<u64>(), Ordering::Relaxed);
        sh.files_total.fetch_add(delta.len() as u64, Ordering::Relaxed);
        copy_files(src, &dst, &delta, sh, &skipped)?;
    }

    // Kiểm tra: mọi file không bị bỏ qua phải có mặt ở đích với cùng kích thước.
    sh.set_stage(format!("Kiểm tra {} …", t.label));
    let skipped = skipped.into_inner().unwrap();
    let check = list_tree(src, Some(&sh.cancel))?;
    for f in &check.files {
        if skipped.contains(&f.rel) {
            continue;
        }
        match fs::metadata(dst.join(&f.rel)) {
            Ok(m) if m.len() == f.len => {}
            // file đã bị ứng dụng xoá giữa chừng: chỉ là cache, bỏ qua
            _ if fs::metadata(src.join(&f.rel)).is_err() => {}
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("Kiểm tra thất bại, thiếu hoặc sai kích thước: {}", f.rel.display()),
                ))
            }
        }
    }
    if !skipped.is_empty() {
        sh.log(format!(
            "{}: {} file bị khoá không được chép (vẫn nằm trong bản cũ, chỉ là cache nên sẽ tự tạo lại).",
            t.label,
            skipped.len()
        ));
    }

    if !finalize {
        sh.log(format!("✔ {} đã chép sẵn sang {}", t.label, dst.display()));
        return Ok(());
    }

    // Chuyển đổi: đổi tên gốc → tạo junction. Lỗi thì khôi phục.
    sh.set_stage(format!("Tạo liên kết {} …", t.label));
    let old = t.free_old_slot().ok_or_else(|| io::Error::other("Quá nhiều bản cũ — hãy xoá bớt .cm_old*"))?;
    fs::rename(src, &old).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!(
                "Không đổi tên được {} ({e}). Có tiến trình (explorer, G HUB, app dùng GPU…) đang giữ file bên trong; \
                 hãy dùng nút \"Hoàn tất khi khởi động lại\" để hệ thống tự đổi tên lúc boot.",
                src.display()
            ),
        )
    })?;
    if let Err(e) = junction::create(&dst, src) {
        let _ = fs::rename(&old, src); // hoàn tác
        return Err(io::Error::new(e.kind(), format!("Không tạo được junction: {e}")));
    }
    if fs::read_dir(src).is_err() {
        let _ = fs::remove_dir(src);
        let _ = fs::rename(&old, src);
        return Err(io::Error::other("Junction tạo xong nhưng không truy cập được, đã hoàn tác"));
    }
    sh.log(format!("✔ {} → {}", t.path.display(), dst.display()));
    Ok(())
}

/// Di chuyển nhiều thư mục; trả về `Ok` nếu không bị huỷ. Lỗi từng mục được ghi vào log.
pub fn run_migrate(targets: Vec<Target>, dest_root: PathBuf, sh: &Shared) {
    run_migrate_ex(targets, dest_root, sh, true)
}

/// `finalize = false`: chỉ chép sẵn + kiểm tra, chưa đổi tên/tạo junction.
pub fn run_migrate_ex(targets: Vec<Target>, dest_root: PathBuf, sh: &Shared, finalize: bool) {
    sh.running.store(true, Ordering::SeqCst);
    sh.reset();
    sh.set_stage("Đang quét thư mục nguồn …");

    let mut plans: Vec<(Target, Listing)> = Vec::new();
    for t in targets {
        if !matches!(status(&t).link, Link::NotMoved) {
            sh.log(format!("Bỏ qua {} (không phải thư mục thật)", t.label));
            continue;
        }
        match list_tree(&t.path, Some(&sh.cancel)) {
            Ok(l) => plans.push((t, l)),
            Err(e) => sh.log(format!("✘ {}: không quét được ({e})", t.label)),
        }
    }
    sh.bytes_total.store(plans.iter().map(|(_, l)| l.bytes()).sum(), Ordering::SeqCst);
    sh.files_total.store(plans.iter().map(|(_, l)| l.files.len() as u64).sum(), Ordering::SeqCst);

    for (t, listing) in &plans {
        if sh.cancelled() {
            break;
        }
        if let Err(e) = migrate_one(t, &dest_root, listing, sh, finalize) {
            if e.kind() == io::ErrorKind::Interrupted {
                sh.log("Đã huỷ. Thư mục gốc trên ổ C vẫn nguyên vẹn.");
                break;
            }
            sh.log(format!("✘ {}: {e}", t.label));
        }
    }
    sh.set_stage(if sh.cancelled() { "Đã huỷ" } else { "Hoàn tất" });
    sh.running.store(false, Ordering::SeqCst);
}

// ───────────────────────── Xoá bản cũ ─────────────────────────

fn remove_tree(p: &Path, sh: &Shared) -> io::Result<()> {
    for entry in fs::read_dir(p)? {
        if sh.cancelled() {
            return Err(cancelled_err());
        }
        let entry = entry?;
        let path = entry.path();
        let meta = entry.metadata()?;
        if is_reparse(&meta) {
            // Chỉ gỡ chính liên kết, tuyệt đối không đi vào bên trong.
            fs::remove_dir(&path).or_else(|_| fs::remove_file(&path))?;
        } else if meta.is_dir() {
            remove_tree(&path, sh)?;
        } else {
            if fs::remove_file(&path).is_err() {
                let mut perm = meta.permissions();
                perm.set_readonly(false);
                let _ = fs::set_permissions(&path, perm);
                fs::remove_file(&path)?;
            }
            sh.bytes_done.fetch_add(meta.len(), Ordering::Relaxed);
            sh.files_done.fetch_add(1, Ordering::Relaxed);
        }
    }
    fs::remove_dir(p)
}

/// Chỉ xoá `.cm_old` khi junction đang hoạt động và đích còn truy cập được.
pub fn can_delete_old(t: &Target) -> bool {
    let s = status(t);
    s.old_exists && matches!(s.link, Link::Moved { dest_ok: true, .. })
}

/// File còn trong `.cm_old` nhưng hoàn toàn không có ở ổ đích (vd. bị khoá lúc chép).
/// Không cần lưu trạng thái: luôn tính lại từ hệ thống file.
/// Lưu ý: file cache bị ứng dụng tự xoá/dọn ở đích cũng được tính — chép lại vô hại.
pub fn find_unsynced(t: &Target) -> io::Result<Vec<FileEntry>> {
    let mut seen = std::collections::HashSet::new();
    Ok(unsynced_by_old(t)?.into_iter().flat_map(|(_, f)| f).filter(|f| seen.insert(f.rel.clone())).collect())
}

/// Như `find_unsynced` nhưng giữ lại bản cũ nào chứa file đó.
fn unsynced_by_old(t: &Target) -> io::Result<Vec<(PathBuf, Vec<FileEntry>)>> {
    let Link::Moved { dest, .. } = status(t).link else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    for old in t.old_paths() {
        let l = list_tree(&old, None)?;
        let missing: Vec<FileEntry> =
            l.files.into_iter().filter(|f| fs::symlink_metadata(dest.join(&f.rel)).is_err()).collect();
        if !missing.is_empty() {
            out.push((old, missing));
        }
    }
    Ok(out)
}

/// Chép lại các file chưa có ở đích từ `.cm_old`.
pub fn run_retry_unsynced(targets: Vec<Target>, sh: &Shared) {
    sh.running.store(true, Ordering::SeqCst);
    sh.reset();
    sh.set_stage("Đang tìm file chưa được chép …");

    let mut plans = Vec::new();
    for t in targets {
        let Link::Moved { dest, dest_ok: true } = status(&t).link else { continue };
        match unsynced_by_old(&t) {
            Ok(v) if !v.is_empty() => plans.push((t, dest, v)),
            Ok(_) => {}
            Err(e) => sh.log(format!("✘ {}: {e}", t.label)),
        }
    }
    sh.bytes_total.store(plans.iter().flat_map(|p| &p.2).flat_map(|(_, f)| f).map(|f| f.len).sum(), Ordering::SeqCst);
    sh.files_total.store(plans.iter().flat_map(|p| &p.2).map(|(_, f)| f.len() as u64).sum(), Ordering::SeqCst);

    'outer: for (t, dest, groups) in &plans {
        sh.set_stage(format!("Đang chép lại file còn thiếu của {} …", t.label));
        for (old, files) in groups {
            if sh.cancelled() {
                break 'outer;
            }
            for f in files {
                if let Some(parent) = dest.join(&f.rel).parent() {
                    let _ = fs::create_dir_all(parent);
                }
            }
            let skipped = Mutex::new(Vec::new());
            match copy_files(old, dest, files, sh, &skipped) {
                Ok(()) => {
                    let n = skipped.into_inner().unwrap().len();
                    if n == 0 {
                        sh.log(format!("✔ {}: đã chép đủ {} file từ {}", t.label, files.len(), old.display()));
                    } else {
                        sh.log(format!("✘ {}: còn {n} file vẫn bị khoá — đóng ứng dụng đang dùng rồi thử lại", t.label));
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                    sh.log("Đã huỷ.");
                    break 'outer;
                }
                Err(e) => sh.log(format!("✘ {}: {e}", t.label)),
            }
        }
    }
    if plans.is_empty() {
        sh.log("Không có file nào còn thiếu.");
    }
    sh.set_stage(if sh.cancelled() { "Đã huỷ" } else { "Hoàn tất" });
    sh.running.store(false, Ordering::SeqCst);
}

pub fn run_delete_old(targets: Vec<Target>, sh: &Shared) {
    sh.running.store(true, Ordering::SeqCst);
    sh.reset();
    sh.set_stage("Đang quét bản cũ …");

    let mut plans = Vec::new();
    for t in targets {
        if !can_delete_old(&t) {
            sh.log(format!("Bỏ qua {} (chưa có liên kết hoạt động)", t.label));
            continue;
        }
        for old in t.old_paths() {
            match list_tree(&old, Some(&sh.cancel)) {
                Ok(l) => plans.push((t.clone(), old, l)),
                Err(e) => sh.log(format!("✘ {}: {e}", t.label)),
            }
        }
    }
    sh.bytes_total.store(plans.iter().map(|(_, _, l)| l.bytes()).sum(), Ordering::SeqCst);
    sh.files_total.store(plans.iter().map(|(_, _, l)| l.files.len() as u64).sum(), Ordering::SeqCst);

    for (t, old, _) in &plans {
        if sh.cancelled() {
            break;
        }
        sh.set_stage(format!("Đang xoá bản cũ {} …", t.label));
        match remove_tree(old, sh) {
            Ok(()) => sh.log(format!("✔ Đã xoá {}", old.display())),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                sh.log("Đã huỷ.");
                break;
            }
            Err(e) => sh.log(format!("✘ {}: {e}", old.display())),
        }
    }
    sh.set_stage(if sh.cancelled() { "Đã huỷ" } else { "Hoàn tất" });
    sh.running.store(false, Ordering::SeqCst);
}

// ───────────── Hoàn tất khi khởi động lại (cho file bị khoá) ─────────────
//
// Một số file nhỏ (*.nvph trong DXCache…) bị explorer, G HUB, Claude… mở độc quyền chỉ vì các
// tiến trình này dùng GPU, nên thư mục không thể đổi tên khi đang đăng nhập.
//
// Đã thử và rút ra (kiểm chứng trên máy thật):
//  • Tác vụ ONSTART thua cuộc đua với phiên đăng nhập (explorer chạy sau ~12 giây).
//  • Nhờ smss (PendingFileRenameOperations) đổi tên: đổi tên thư mục thật thì chạy tốt, nhưng
//    đổi tên một *junction* trỏ sang ổ D: thì thất bại — lúc đó smss chưa với tới ổ D:.
//
// Thiết kế hiện tại:
//  1. Tạo sẵn `<tên>.cm_new` là thư mục THẬT, RỖNG, ACL chỉ cho SYSTEM/Admin ghi.
//  2. smss (trước mọi tiến trình) đổi tên: `<tên>` → `<tên>.cm_old[n]`, rồi `<tên>.cm_new` → `<tên>`.
//     Cả hai đều là thư mục thật trên ổ C nên chạy được. Người dùng thường không tạo được file
//     trong thư mục rỗng này, nên không ứng dụng nào kịp làm nó khác rỗng.
//  3. Tác vụ SYSTEM lúc khởi động (ổ D: đã sẵn sàng) thay thư mục rỗng bằng junction → ổ đích.
//     Thua cuộc đua cũng vô hại vì thư mục vẫn rỗng; tác vụ cứ thử lại tới khi xong.

pub const BOOT_TASK: &str = "NvidiaCacheMoverJunction";

pub fn cm_new_path(t: &Target) -> PathBuf {
    let mut s = t.path.clone().into_os_string();
    s.push(".cm_new");
    PathBuf::from(s)
}

/// Đã đăng ký đổi tên ở lần khởi động tới (còn thư mục thật + có thư mục rỗng `.cm_new`).
pub fn pending_swap(t: &Target) -> bool {
    matches!(status(t).link, Link::NotMoved)
        && fs::symlink_metadata(cm_new_path(t)).map(|m| m.is_dir() && !is_reparse(&m)).unwrap_or(false)
}

fn move_on_reboot(from: &Path, to: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT};
    let (f, t) = (wide(&from.to_string_lossy()), wide(&to.to_string_lossy()));
    // SAFETY: hai chuỗi NUL-terminated hợp lệ tồn tại suốt lời gọi.
    if unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), MOVEFILE_DELAY_UNTIL_REBOOT) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Kiểm tra registry thật sự có phép đổi tên đang chờ (chứa `marker`).
pub fn reboot_ops_registered(marker: &str) -> bool {
    hidden("reg")
        .args(["query", r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager", "/v", "PendingFileRenameOperations"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains(marker))
        .unwrap_or(false)
}

/// Mở URL bằng trình duyệt mặc định (không thu thập/gửi dữ liệu nào từ app).
pub fn open_url(url: &str) -> io::Result<()> {
    hidden("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn().map(|_| ())
}

fn hidden(cmd: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(cmd);
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

fn run_ok(cmd: &mut std::process::Command, what: &str) -> io::Result<()> {
    let out = cmd.output()?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        Err(io::Error::other(format!("{what} lỗi: {}", msg.trim())))
    }
}

pub fn boot_dir() -> PathBuf {
    env_path("ProgramData").unwrap_or_else(|| PathBuf::from("C:\\ProgramData")).join("NvidiaCacheMoverBoot")
}

/// Tạo thư mục rỗng `.cm_new` chỉ SYSTEM/Administrators được ghi (Users chỉ đọc).
fn make_locked_empty_dir(p: &Path) -> io::Result<()> {
    if let Ok(m) = fs::symlink_metadata(p) {
        if is_reparse(&m) || fs::read_dir(p).map(|mut d| d.next().is_some()).unwrap_or(true) {
            // junction cũ (bản trước) hoặc không rỗng
            fs::remove_dir(p).map_err(|e| io::Error::new(e.kind(), format!("Không dọn được {}: {e}", p.display())))?;
        } else {
            fs::remove_dir(p)?;
        }
    }
    fs::create_dir(p)?;
    run_ok(
        hidden("icacls").arg(p).args([
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-18:(OI)(CI)F",
            "/grant:r",
            "*S-1-5-32-544:(OI)(CI)F",
            "/grant:r",
            "*S-1-5-32-545:(OI)(CI)RX",
        ]),
        "icacls",
    )
}

pub fn schedule_swap_at_reboot(t: &Target, dest_root: &Path) -> io::Result<()> {
    if !is_elevated() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "Cần quyền Administrator"));
    }
    if !matches!(status(t).link, Link::NotMoved) {
        return Err(io::Error::other("Không phải thư mục thật"));
    }
    let (dst, new) = (dest_for(dest_root, t), cm_new_path(t));
    let old = t.free_old_slot().ok_or_else(|| io::Error::other("Quá nhiều bản cũ — hãy xoá bớt .cm_old*"))?;
    if pending_swap(t) {
        return Ok(()); // đã đăng ký trước đó
    }
    fs::create_dir_all(&dst)?;
    make_locked_empty_dir(&new)?;

    // Danh sách việc cho tác vụ khởi động (ghi nối thêm).
    let dir = boot_dir();
    fs::create_dir_all(&dir)?;
    let job = dir.join("pending.txt");
    let mut text = fs::read_to_string(&job).unwrap_or_default();
    text += &format!("{}\t{}\n", t.path.display(), dst.display());
    fs::write(&job, text)?;

    if let Err(e) = move_on_reboot(&t.path, &old).and_then(|_| move_on_reboot(&new, &t.path)) {
        let _ = fs::remove_dir(&new);
        return Err(io::Error::new(e.kind(), format!("Không đăng ký được đổi tên khi khởi động: {e}")));
    }
    Ok(())
}

/// Tạo tác vụ SYSTEM chạy lúc khởi động để gắn junction. Gọi một lần sau khi đã đăng ký các mục.
fn install_boot_task() -> io::Result<()> {
    let dir = boot_dir();
    let exe = dir.join("ncm.exe"); // bản sao cố định, tránh phụ thuộc vị trí file gốc
    if let Err(e) = fs::copy(std::env::current_exe()?, &exe) {
        if !exe.exists() {
            return Err(e);
        }
    }
    run_ok(
        hidden("schtasks")
            .args(["/Create", "/F", "/TN", BOOT_TASK, "/SC", "ONSTART", "/RU", "SYSTEM", "/RL", "HIGHEST", "/TR"])
            .arg(format!("{} --finish-junction", exe.display())),
        "schtasks",
    )
}

/// Chép sẵn dữ liệu rồi đăng ký đổi tên ở lần khởi động tới.
pub fn run_prepare_boot(targets: Vec<Target>, dest_root: PathBuf, sh: &Shared) {
    run_migrate_ex(targets.clone(), dest_root.clone(), sh, false);
    if sh.cancelled() {
        return;
    }
    let mut any = false;
    for t in targets.iter().filter(|t| matches!(status(t).link, Link::NotMoved) && !pending_swap(t)) {
        match schedule_swap_at_reboot(t, &dest_root) {
            Ok(()) => {
                any = true;
                sh.log(format!("✔ {}: đã đăng ký đổi tên lúc khởi động", t.label));
            }
            Err(e) => sh.log(format!("✘ {}: {e}", t.label)),
        }
    }
    if !any {
        return;
    }
    if let Err(e) = install_boot_task() {
        sh.log(format!("✘ Không tạo được tác vụ gắn junction: {e}"));
        return;
    }
    if reboot_ops_registered(".cm_new") {
        sh.log("✔ Đã xác nhận trong registry + tạo tác vụ. Hãy RESTART máy (không phải Shut down).");
        sh.boot_ready.store(true, Ordering::SeqCst);
    } else {
        sh.log("⚠ Không thấy mục đăng ký trong registry — kết quả chưa chắc chắn.");
    }
}

/// Một lượt cố gắng biến `src` thành junction → `dst`. `true` = xong.
fn try_junction(src: &Path, dst: &Path, log: &mut Vec<String>) -> bool {
    let _ = fs::create_dir_all(dst);
    match fs::symlink_metadata(src) {
        Ok(m) if is_reparse(&m) => true,
        Ok(m) if m.is_dir() => {
            let empty = fs::read_dir(src).map(|mut d| d.next().is_none()).unwrap_or(false);
            if !empty {
                log.push(format!("{} không rỗng (chưa thể thay bằng junction)", src.display()));
                return false;
            }
            if fs::remove_dir(src).is_err() {
                return false;
            }
            match junction::create(dst, src) {
                Ok(()) => {
                    log.push(format!("✔ {} → {}", src.display(), dst.display()));
                    true
                }
                Err(e) => {
                    let _ = fs::create_dir(src);
                    log.push(format!("junction lỗi: {e}"));
                    false
                }
            }
        }
        Ok(_) => false,
        // smss chưa/không tạo được thư mục: tạo junction thẳng
        Err(_) => match junction::create(dst, src) {
            Ok(()) => {
                log.push(format!("✔ {} → {} (tạo mới)", src.display(), dst.display()));
                true
            }
            Err(e) => {
                log.push(format!("junction lỗi: {e}"));
                false
            }
        },
    }
}

/// Điểm vào của tác vụ khởi động (`--finish-junction`), chạy không GUI dưới SYSTEM.
pub fn finish_junction() {
    let dir = boot_dir();
    let Ok(text) = fs::read_to_string(dir.join("pending.txt")) else { return };
    let mut todo: Vec<(PathBuf, PathBuf)> = text
        .lines()
        .filter_map(|l| l.split_once('\t').map(|(a, b)| (PathBuf::from(a), PathBuf::from(b))))
        .collect();
    let mut log = vec![format!("bắt đầu, {} mục", todo.len())];
    let start = std::time::Instant::now();
    while !todo.is_empty() && start.elapsed() < std::time::Duration::from_secs(900) {
        todo.retain(|(src, dst)| !try_junction(src, dst, &mut log));
        if todo.is_empty() {
            break;
        }
        let fast = start.elapsed() < std::time::Duration::from_secs(120);
        thread::sleep(std::time::Duration::from_secs(if fast { 1 } else { 15 }));
    }
    log.dedup();
    log.push(if todo.is_empty() { "HOÀN TẤT".into() } else { "CHƯA XONG — sẽ thử lại ở lần khởi động sau".to_string() });
    let _ = fs::write(dir.join("boot.log"), log.join("\n"));
    if todo.is_empty() {
        let _ = hidden("schtasks").args(["/Delete", "/F", "/TN", BOOT_TASK]).output();
        let _ = fs::remove_file(dir.join("pending.txt"));
    }
}

/// Dọn tác vụ khởi động của các phiên bản trước (không còn dùng).
pub fn cleanup_legacy_boot_task() {
    if !is_elevated() {
        return;
    }
    let legacy = env_path("ProgramData").unwrap_or_else(|| PathBuf::from("C:\\ProgramData")).join("NvidiaCacheMover");
    if legacy.exists() {
        let _ = hidden("schtasks").args(["/Delete", "/F", "/TN", "NvidiaCacheMoverFinish"]).output();
        let _ = fs::remove_dir_all(legacy);
    }
}



// ───────────────────────── Hoàn tác ─────────────────────────

pub fn can_restore(t: &Target) -> bool {
    matches!(status(t).link, Link::Moved { dest_ok: true, .. })
}

fn restore_one(t: &Target, dest: &Path, listing: &Listing, sh: &Shared) -> io::Result<()> {
    let src = &t.path;
    let mut tmp_s = src.clone().into_os_string();
    tmp_s.push(".cm_restore");
    let tmp = PathBuf::from(tmp_s);
    let old = t.old_paths().into_iter().next().unwrap_or_else(|| t.old_path());

    sh.set_stage(format!("Đang chép {} về ổ gốc …", t.label));
    // Dùng lại bản .cm_old làm nền nếu còn: chỉ cần chép phần thay đổi.
    if fs::symlink_metadata(&tmp).is_err() {
        if fs::symlink_metadata(&old).is_ok() {
            fs::rename(&old, &tmp)?;
        } else {
            fs::create_dir_all(&tmp)?;
        }
    }
    for d in &listing.dirs {
        fs::create_dir_all(tmp.join(d))?;
    }
    let skipped = Mutex::new(Vec::new());
    copy_files(dest, &tmp, &listing.files, sh, &skipped)?;
    if let Some(f) = skipped.into_inner().unwrap().first() {
        return Err(io::Error::other(format!("Không chép được (đang bị khoá): {}", f.display())));
    }

    sh.set_stage(format!("Kiểm tra {} …", t.label));
    for f in &listing.files {
        match fs::metadata(tmp.join(&f.rel)) {
            Ok(m) if m.len() == f.len => {}
            _ if fs::metadata(dest.join(&f.rel)).is_err() => {}
            _ => return Err(io::Error::new(io::ErrorKind::InvalidData, format!("Kiểm tra thất bại: {}", f.rel.display()))),
        }
    }

    sh.set_stage(format!("Gỡ liên kết {} …", t.label));
    fs::remove_dir(src)?; // chỉ gỡ junction, không đụng dữ liệu đích
    if let Err(e) = fs::rename(&tmp, src) {
        let _ = junction::create(dest, src); // hoàn tác
        return Err(io::Error::new(e.kind(), format!("Không đổi tên được thư mục khôi phục: {e}")));
    }
    sh.log(format!("✔ Đã khôi phục {}", src.display()));

    // Dữ liệu ở đích giờ thừa → xoá, có tính vào tiến trình.
    sh.set_stage(format!("Xoá dữ liệu cũ ở ổ đích ({}) …", t.label));
    sh.bytes_total.fetch_add(listing.bytes(), Ordering::Relaxed);
    sh.files_total.fetch_add(listing.files.len() as u64, Ordering::Relaxed);
    if let Err(e) = remove_tree(dest, sh) {
        sh.log(format!("⚠ Không xoá hết được {}: {e}", dest.display()));
    }
    Ok(())
}

pub fn run_restore(targets: Vec<Target>, sh: &Shared) {
    sh.running.store(true, Ordering::SeqCst);
    sh.reset();
    sh.set_stage("Đang quét ổ đích …");

    let mut plans = Vec::new();
    for t in targets {
        let Link::Moved { dest, dest_ok: true } = status(&t).link else {
            sh.log(format!("Bỏ qua {} (chưa có liên kết hoạt động)", t.label));
            continue;
        };
        match list_tree(&dest, Some(&sh.cancel)) {
            Ok(l) => plans.push((t, dest, l)),
            Err(e) => sh.log(format!("✘ {}: {e}", t.label)),
        }
    }
    sh.bytes_total.store(plans.iter().map(|(_, _, l)| l.bytes()).sum(), Ordering::SeqCst);
    sh.files_total.store(plans.iter().map(|(_, _, l)| l.files.len() as u64).sum(), Ordering::SeqCst);

    for (t, dest, listing) in &plans {
        if sh.cancelled() {
            break;
        }
        if let Err(e) = restore_one(t, dest, listing, sh) {
            if e.kind() == io::ErrorKind::Interrupted {
                sh.log("Đã huỷ. Liên kết vẫn hoạt động, dữ liệu ở ổ đích còn nguyên.");
                break;
            }
            sh.log(format!("✘ {}: {e}", t.label));
        }
    }
    sh.set_stage(if sh.cancelled() { "Đã huỷ" } else { "Hoàn tất" });
    sh.running.store(false, Ordering::SeqCst);
}

// ───────────────────────── Ổ đĩa & quyền ─────────────────────────

#[derive(Clone, Debug)]
pub struct Drive {
    pub letter: char,
    pub free: u64,
    pub total: u64,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let w = wide(&path.to_string_lossy());
    let (mut free, mut total, mut total_free) = (0u64, 0u64, 0u64);
    // SAFETY: con trỏ trỏ tới biến cục bộ hợp lệ, chuỗi kết thúc bằng NUL.
    let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, &mut total_free) };
    (ok != 0).then_some((free, total))
}

/// Các ổ cứng cố định (không gồm USB/mạng/CD).
pub fn fixed_drives() -> Vec<Drive> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: các hàm Win32 không có tiền điều kiện đặc biệt.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let root = format!("{letter}:\\");
            let w = wide(&root);
            // SAFETY: w là chuỗi NUL-terminated hợp lệ.
            if unsafe { GetDriveTypeW(w.as_ptr()) } != DRIVE_FIXED {
                return None;
            }
            let (free, total) = disk_space(Path::new(&root))?;
            Some(Drive { letter, free, total })
        })
        .collect()
}

pub fn drive_letter(p: &Path) -> Option<char> {
    let s = p.to_string_lossy();
    let mut c = s.chars();
    let l = c.next()?;
    (c.next()? == ':' && l.is_ascii_alphabetic()).then(|| l.to_ascii_uppercase())
}

pub fn is_elevated() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: token được mở và đóng đúng cách; buffer đúng kích thước TOKEN_ELEVATION.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

/// Khởi động lại máy NGAY, ép đóng mọi ứng dụng (không hỏi lưu). Cần quyền Administrator.
pub fn restart_now() -> io::Result<()> {
    run_ok(hidden("shutdown").args(["/r", "/f", "/t", "0"]), "shutdown")
}

/// Mở lại chính ứng dụng với quyền Administrator (hiện hộp thoại UAC).
pub fn relaunch_as_admin() -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let exe = std::env::current_exe()?;
    std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &format!("Start-Process -FilePath '{}' -Verb RunAs", exe.display().to_string().replace('\'', "''")),
        ])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .spawn()?;
    Ok(())
}

pub fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{bytes} B") } else { format!("{v:.1} {}", U[i]) }
}

// ───────────────────────── Test ─────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_target(path: PathBuf) -> Target {
        Target { id: "Fake", label: "Fake", note: "", path, needs_admin: false }
    }

    fn make_cache(root: &Path) {
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::write(root.join("a.bin"), vec![1u8; 1000]).unwrap();
        fs::write(root.join("sub/b.bin"), vec![2u8; 2000]).unwrap();
        fs::write(root.join("sub/deep/c.bin"), vec![3u8; 3000]).unwrap();
        fs::write(root.join("empty.bin"), b"").unwrap();
        fs::create_dir_all(root.join("emptydir")).unwrap();
    }

    #[test]
    fn migrate_then_delete_old() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("DXCache");
        let dest_root = tmp.path().join("dest");
        make_cache(&src);
        let t = fake_target(src.clone());
        let sh = Shared::default();

        run_migrate(vec![t.clone()], dest_root.clone(), &sh);
        assert!(sh.log.lock().unwrap().iter().any(|l| l.starts_with('✔')), "{:?}", sh.log.lock().unwrap());

        // junction hoạt động, đọc/ghi xuyên qua đường dẫn gốc
        let st = status(&t);
        assert!(matches!(st.link, Link::Moved { dest_ok: true, .. }));
        assert!(st.old_exists);
        assert_eq!(fs::read(src.join("sub/deep/c.bin")).unwrap().len(), 3000);
        assert!(src.join("emptydir").is_dir());
        fs::write(src.join("new_app.bin"), b"x").unwrap(); // "ứng dụng mới" ghi vào đường dẫn cũ
        assert!(dest_root.join("Fake/new_app.bin").exists());
        assert_eq!(sh.bytes_done.load(Ordering::SeqCst), 6000);

        // xoá bản cũ: không được đụng vào dữ liệu ở đích
        assert!(can_delete_old(&t));
        run_delete_old(vec![t.clone()], &sh);
        assert!(!t.old_path().exists());
        assert!(dest_root.join("Fake/a.bin").exists());
        assert_eq!(fs::read(src.join("sub/b.bin")).unwrap().len(), 2000);
    }

    #[test]
    fn rerun_is_idempotent_and_cannot_delete_without_link() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("GLCache");
        make_cache(&src);
        let t = fake_target(src.clone());
        // chưa di chuyển: không cho xoá
        assert!(!can_delete_old(&t));
        let sh = Shared::default();
        run_migrate(vec![t.clone()], tmp.path().join("d"), &sh);
        run_migrate(vec![t.clone()], tmp.path().join("d"), &sh); // lần 2: bỏ qua, không lỗi
        assert!(matches!(status(&t).link, Link::Moved { .. }));
    }

    #[test]
    fn delete_old_does_not_follow_inner_junction() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("Cache");
        let precious = tmp.path().join("precious");
        fs::create_dir_all(&precious).unwrap();
        fs::write(precious.join("keep.txt"), b"keep").unwrap();
        make_cache(&src);
        junction::create(&precious, src.join("link")).unwrap();
        let t = fake_target(src.clone());
        let sh = Shared::default();
        run_migrate(vec![t.clone()], tmp.path().join("d"), &sh);
        run_delete_old(vec![t.clone()], &sh);
        assert!(!t.old_path().exists(), "{:?}", sh.log.lock().unwrap());
        assert!(precious.join("keep.txt").exists(), "junction bên trong bị đi theo!");
    }

    #[test]
    fn restore_brings_data_back_incl_new_files() {
        for keep_old in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let src = tmp.path().join("DXCache");
            let dest_root = tmp.path().join("dest");
            make_cache(&src);
            let t = fake_target(src.clone());
            let sh = Shared::default();
            run_migrate(vec![t.clone()], dest_root.clone(), &sh);
            fs::write(src.join("sub/new.bin"), vec![9u8; 500]).unwrap();
            if !keep_old {
                run_delete_old(vec![t.clone()], &sh);
            }
            assert!(can_restore(&t));
            run_restore(vec![t.clone()], &sh);
            let log = format!("{:?}", sh.log.lock().unwrap());
            assert_eq!(status(&t).link, Link::NotMoved, "{log}");
            assert!(!status(&t).old_exists);
            assert_eq!(fs::read(src.join("sub/deep/c.bin")).unwrap().len(), 3000, "{log}");
            assert_eq!(fs::read(src.join("sub/new.bin")).unwrap().len(), 500, "{log}");
            assert!(src.join("emptydir").is_dir());
            assert!(!dest_root.join("Fake").exists(), "{log}");
            assert!(!can_restore(&t));
        }
    }

    #[test]
    fn unsynced_detected_and_retried() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("DXCache");
        let dest_root = tmp.path().join("dest");
        make_cache(&src);
        let t = fake_target(src.clone());
        let sh = Shared::default();
        run_migrate(vec![t.clone()], dest_root.clone(), &sh);
        assert!(find_unsynced(&t).unwrap().is_empty());

        // giả lập file bị bỏ qua lúc chép
        fs::remove_file(dest_root.join("Fake/sub/deep/c.bin")).unwrap();
        let missing = find_unsynced(&t).unwrap();
        assert_eq!(missing.len(), 1);
        assert!(missing[0].rel.ends_with("c.bin"));

        run_retry_unsynced(vec![t.clone()], &sh);
        assert!(find_unsynced(&t).unwrap().is_empty());
        assert_eq!(fs::read(src.join("sub/deep/c.bin")).unwrap().len(), 3000);
    }

    #[test]
    fn precopy_leaves_source_untouched_then_finalize() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("DXCache");
        let dest_root = tmp.path().join("dest");
        make_cache(&src);
        let t = fake_target(src.clone());
        let sh = Shared::default();

        // bước 1: chỉ chép sẵn, chưa đụng gì vào thư mục gốc
        run_migrate_ex(vec![t.clone()], dest_root.clone(), &sh, false);
        assert_eq!(status(&t).link, Link::NotMoved);
        assert!(dest_root.join("Fake/sub/b.bin").exists());
        fs::write(src.join("late.bin"), b"late").unwrap(); // file xuất hiện sau khi chép sẵn

        // bước 2: chạy lại bản đầy đủ (tương đương phần việc còn lại) → đồng bộ phần chênh
        run_migrate(vec![t.clone()], dest_root.clone(), &sh);
        assert!(matches!(status(&t).link, Link::Moved { dest_ok: true, .. }));
        assert!(dest_root.join("Fake/late.bin").exists(), "phần chênh phải được đồng bộ");
        assert!(find_unsynced(&t).unwrap().is_empty());
        assert!(!pending_swap(&t));
    }

    #[test]
    fn locked_empty_dir_blocks_normal_user_and_junction_replaces_it() {
        let tmp = tempfile::tempdir().unwrap();
        let (dst, new) = (tmp.path().join("dst"), tmp.path().join("DXCache.cm_new"));
        fs::create_dir_all(&dst).unwrap();
        fs::write(dst.join("x.bin"), b"data").unwrap();
        // thay thế cả thư mục .cm_new cũ dạng junction (bản trước) lẫn chưa tồn tại
        junction::create(&dst, &new).unwrap();
        make_locked_empty_dir(&new).unwrap();
        assert!(fs::symlink_metadata(&new).map(|m| !is_reparse(&m)).unwrap());
        assert!(fs::read_dir(&new).unwrap().next().is_none());
        assert!(dst.join("x.bin").exists(), "không được đụng vào dữ liệu đích khi gỡ junction cũ");
        if !is_elevated() {
            assert!(fs::write(new.join("a.bin"), b"x").is_err(), "người dùng thường không được tạo file");
        }
        // tác vụ khởi động (SYSTEM/Admin) thay bằng junction
        let mut log = Vec::new();
        if is_elevated() {
            assert!(try_junction(&new, &dst, &mut log), "{log:?}");
            assert_eq!(fs::read(new.join("x.bin")).unwrap(), b"data");
        }
        // thư mục không rỗng thì không được đụng vào
        let busy = tmp.path().join("busy");
        fs::create_dir_all(&busy).unwrap();
        fs::write(busy.join("f"), b"1").unwrap();
        assert!(!try_junction(&busy, &dst, &mut log));
        assert!(busy.join("f").exists());
        // thư mục chưa tồn tại → tạo junction thẳng
        let missing = tmp.path().join("missing");
        assert!(try_junction(&missing, &dst, &mut log));
        assert_eq!(fs::read(missing.join("x.bin")).unwrap(), b"data");
    }

    #[test]
    fn second_migration_uses_next_old_slot() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("DXCache");
        make_cache(&src);
        fs::create_dir_all(tmp.path().join("DXCache.cm_old")).unwrap(); // bản cũ từ lần trước
        let t = fake_target(src.clone());
        let sh = Shared::default();
        run_migrate(vec![t.clone()], tmp.path().join("d"), &sh);
        assert!(matches!(status(&t).link, Link::Moved { .. }), "{:?}", sh.log.lock().unwrap());
        assert_eq!(t.old_paths().len(), 2);
        run_delete_old(vec![t.clone()], &sh);
        assert!(t.old_paths().is_empty());
    }

    #[test]
    fn drive_letter_parse() {
        assert_eq!(drive_letter(Path::new(r"d:\x")), Some('D'));
        assert_eq!(drive_letter(Path::new(r"\\srv\share")), None);
    }
}
