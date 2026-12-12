#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod i18n;
mod ui;

use core::{human, Drive, Link, Shared, Status, Target};
use eframe::egui::{self, vec2, Align, Color32, Frame, Layout, Margin, RichText, Stroke};
use i18n::{core_text, Lang};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ui::{Icon, Kind, ACCENT, BORDER, DANGER, FG, MUTED, RAISED, SUCCESS, WARNING};

const MARGIN: u64 = 1 << 30; // chừa 1 GB trống ở ổ đích
const NARROW: f32 = 850.0; // dưới ngưỡng này: xếp cột phải xuống dưới danh sách
const SIDE_W: f32 = 310.0;
const GAP: f32 = 16.0;

type Sizes = Arc<Mutex<HashMap<&'static str, (u64, u64)>>>; // id -> (số file, bytes) đang chiếm trên C

struct Row {
    t: Target,
    selected: bool,
    status: Status,
}

impl Row {
    /// Đã chuyển xong, liên kết hoạt động và đủ quyền → có thể chọn để hoàn tác.
    fn can_rollback(&self, elevated: bool) -> bool {
        matches!(self.status.link, Link::Moved { dest_ok: true, .. }) && (!self.t.needs_admin || elevated)
    }
}

struct App {
    rows: Vec<Row>,
    sizes: Sizes,
    scanning: Arc<std::sync::atomic::AtomicBool>,
    drives: Vec<Drive>,
    dest: String,
    shared: Arc<Shared>,
    elevated: bool,
    lang: Lang,
    confirm_delete: bool,
    confirm_restore: bool,
    /// Hộp hỏi khởi động lại sau khi "Hoàn tất khi khởi động lại" chạy xong.
    restart_prompt: bool,
    /// Người dùng đã tick "đã lưu công việc" (mở khoá nút Restart now).
    restart_saved: bool,
    /// Hộp Donate (chỉ mở khi người dùng bấm nút ở footer).
    donate_open: bool,
    /// Các mục đang chờ hoàn tất ở lần khởi động tới.
    pending_boot: Option<Vec<String>>,
    /// Kết quả kiểm tra file thiếu khi mở hộp xoá: None = đang kiểm tra.
    unsynced: Arc<Mutex<Option<Vec<Unsynced>>>>,
    started: Option<Instant>,
    was_running: bool,
    logo: Option<egui::TextureHandle>,
    #[cfg(debug_assertions)]
    demo: bool,
    #[cfg(debug_assertions)]
    demo_ppp: Option<f32>,
    #[cfg(debug_assertions)]
    demo_anim: Option<Instant>,
}

struct Unsynced {
    label: &'static str,
    count: usize,
    bytes: u64,
    samples: Vec<String>,
}

/// Dữ liệu hiển thị của một dòng cache (tính trước để không mượn self khi vẽ).
struct RowView {
    label: String,
    note: String,
    status: String,
    color: Color32,
    detail: Option<String>,
    target: Option<(String, Color32)>,
}

/// Hàng căn phải có chiều cao cố định (tránh layout phải→trái chiếm hết chiều cao).
fn rtl_row<R>(ui: &mut egui::Ui, h: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, h), Layout::right_to_left(Align::Center), add).inner
}

impl App {
    fn new(logo: Option<egui::TextureHandle>) -> Self {
        let elevated = core::is_elevated();
        let drives = core::fixed_drives();
        let sys = core::drive_letter(Path::new(&std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())));
        let best = drives
            .iter()
            .filter(|d| Some(d.letter) != sys)
            .max_by_key(|d| d.free)
            .map(|d| format!("{}:\\NVIDIA_Cache", d.letter))
            .unwrap_or_default();
        let mut app = Self {
            rows: Vec::new(),
            sizes: Default::default(),
            scanning: Default::default(),
            drives,
            dest: best,
            shared: Arc::new(Shared::default()),
            elevated,
            lang: Lang::En,
            confirm_delete: false,
            confirm_restore: false,
            restart_prompt: false,
            restart_saved: false,
            donate_open: false,
            pending_boot: None,
            unsynced: Default::default(),
            started: None,
            was_running: false,
            logo,
            #[cfg(debug_assertions)]
            demo: false,
            #[cfg(debug_assertions)]
            demo_ppp: None,
            #[cfg(debug_assertions)]
            demo_anim: None,
        };
        #[cfg(debug_assertions)]
        if std::env::var_os("NCM_DEMO").is_some() {
            app.load_demo();
            return app;
        }
        app.refresh();
        app
    }

    /// Chỉ bản debug: state giả để chụp/kiểm tra giao diện, tuyệt đối không chạm dữ liệu thật.
    #[cfg(debug_assertions)]
    fn load_demo(&mut self) {
        let mk = |id: &'static str, label: &'static str, note: &'static str, p: &str, admin: bool| Target {
            id,
            label,
            note,
            path: PathBuf::from(p),
            needs_admin: admin,
        };
        let moved = |d: &str, old: bool| Status { link: Link::Moved { dest: PathBuf::from(d), dest_ok: true }, old_exists: old };
        let mode = std::env::var("NCM_DEMO").unwrap_or_default();
        if std::env::var("NCM_LANG").is_ok_and(|v| v == "vi") {
            self.lang = Lang::Vi;
        }
        self.dest = "D:\\NVIDIA_Cache".into();
        self.elevated = mode != "noadmin";
        self.rows = vec![
            Row { t: mk("DXCache", "DXCache", "Shader cache DirectX (game)", "C:\\Demo\\Users\\someone\\AppData\\Local\\NVIDIA\\DXCache", false), selected: mode == "ready" || mode == "anim", status: if mode == "ready" || mode == "anim" { Status { link: Link::NotMoved, old_exists: false } } else { moved("D:\\NVIDIA_Cache\\DXCache", true) } },
            Row { t: mk("GLCache", "GLCache", "Shader cache OpenGL / Vulkan", "C:\\Demo\\Users\\someone\\AppData\\Local\\NVIDIA\\GLCache", false), selected: mode == "rb" || mode == "restore", status: moved("D:\\NVIDIA_Cache\\GLCache", false) },
            Row { t: mk("ComputeCache", "ComputeCache", "Cache CUDA / compute", "C:\\Demo\\Users\\someone\\AppData\\Roaming\\NVIDIA\\ComputeCache", false), selected: false, status: Status { link: Link::Moved { dest: PathBuf::from("D:\\NVIDIA_Cache\\ComputeCache"), dest_ok: false }, old_exists: false } },
            Row { t: mk("D3DSCache", "D3DSCache", "Shader cache DirectX của Windows (GPU NVIDIA dùng chung)", "C:\\Demo\\Users\\someone\\AppData\\Local\\D3DSCache", false), selected: false, status: Status { link: Link::Missing, old_exists: false } },
            Row { t: mk("NGX", "NGX (DLSS)", "Model DLSS / NGX đã tải", "C:\\Demo\\ProgramData\\NVIDIA\\NGX", true), selected: false, status: Status { link: Link::NotMoved, old_exists: false } },
        ];
        {
            let mut s = self.sizes.lock().unwrap();
            s.insert("DXCache", (684, 75_295_000_000));
            s.insert("D3DSCache", (92, 7_800_000_000));
            s.insert("NGX", (143, 1_073_000_000));
        }
        self.pending_boot = (mode == "pending").then(|| vec!["NGX (DLSS)".to_string()]);
        if mode == "dialog" || mode == "restore" {
            self.confirm_delete = mode == "dialog";
            self.confirm_restore = mode == "restore";
            *self.unsynced.lock().unwrap() = Some(vec![Unsynced { label: "DXCache", count: 8, bytes: 262_144, samples: vec!["demo-a.nvph".into(), "demo-b.nvph".into()] }]);
        }
        let sh = &self.shared;
        sh.bytes_total.store(75_000_000_000, Ordering::SeqCst);
        sh.bytes_done.store(31_500_000_000, Ordering::SeqCst);
        sh.files_total.store(684, Ordering::SeqCst);
        sh.files_done.store(310, Ordering::SeqCst);
        *sh.stage.lock().unwrap() = "Đang sao chép DXCache …".into();
        sh.log.lock().unwrap().extend([
            r"✔ C:\Demo\Users\someone\AppData\Local\NVIDIA\GLCache → D:\NVIDIA_Cache\GLCache".to_string(),
            "Bỏ qua (đang bị khoá): 7f3a91c2.nvph".to_string(),
            r"✔ Đã xoá C:\Demo\Users\someone\AppData\Local\NVIDIA\GLCache.cm_old".to_string(),
        ]);
        self.started = Some(Instant::now() - Duration::from_secs(60));
        if let Some(p) = std::env::var("NCM_PPP").ok().and_then(|v| v.parse::<f32>().ok()) {
            self.demo_ppp = Some(p);
        }
        if mode == "restartdlg" || mode == "restartchk" {
            self.restart_prompt = true;
            self.restart_saved = mode == "restartchk";
            self.pending_boot = Some(vec!["DXCache".to_string(), "GLCache".to_string()]);
        }
        if mode == "donate" {
            self.donate_open = true;
        }
        if mode == "anim" {
            self.demo_anim = Some(Instant::now());
        }
        self.demo = true;
    }

    /// Chỉ bản debug: hoạt ảnh tiến trình giả (để quay GIF minh hoạ), không chạm file thật.
    #[cfg(debug_assertions)]
    fn demo_tick(&mut self, ctx: &egui::Context) {
        let Some(t0) = self.demo_anim else { return };
        ctx.request_repaint();
        let t = t0.elapsed().as_secs_f32() - 4.0; // 4 s đứng yên trước khi chạy
        let sh = &self.shared;
        let total = 75_000_000_000u64;
        if t <= 0.0 {
            sh.bytes_total.store(0, Ordering::SeqCst);
            sh.bytes_done.store(0, Ordering::SeqCst);
            sh.files_total.store(0, Ordering::SeqCst);
            sh.files_done.store(0, Ordering::SeqCst);
            sh.log.lock().unwrap().clear();
            sh.stage.lock().unwrap().clear();
            return;
        }
        let frac = (t / 8.0).min(1.0);
        sh.bytes_total.store(total, Ordering::SeqCst);
        sh.bytes_done.store((total as f32 * frac) as u64, Ordering::SeqCst);
        sh.files_total.store(684, Ordering::SeqCst);
        sh.files_done.store((684.0 * frac) as u64, Ordering::SeqCst);
        self.started = Some(Instant::now() - Duration::from_secs_f32(t * 14.0)); // tốc độ hiển thị thực tế (~600 MB/s)
        let stage = match t {
            t if t < 0.6 => "Đang quét thư mục nguồn …",
            t if t < 6.0 => "Đang sao chép DXCache …",
            t if t < 6.8 => "Kiểm tra DXCache …",
            t if t < 8.0 => "Tạo liên kết DXCache …",
            _ => "Hoàn tất",
        };
        *sh.stage.lock().unwrap() = stage.into();
        let lines = [
            (2.0, "Bỏ qua (đang bị khoá): 7f3a91c2.nvph"),
            (6.0, r"✔ DXCache đã chép sẵn sang D:\NVIDIA_Cache\DXCache"),
            (7.4, r"✔ C:\Demo\Users\someone\AppData\Local\NVIDIA\DXCache → D:\NVIDIA_Cache\DXCache"),
        ];
        *sh.log.lock().unwrap() = lines.iter().filter(|(at, _)| t >= *at).map(|(_, l)| l.to_string()).collect();
        if t >= 8.0 {
            if let Some(r) = self.rows.iter_mut().find(|r| r.t.id == "DXCache") {
                r.selected = false;
                r.status = Status { link: Link::Moved { dest: PathBuf::from(r"D:\NVIDIA_Cache\DXCache"), dest_ok: true }, old_exists: true };
            }
        }
    }

    /// Đọc lại danh sách + trạng thái, quét dung lượng ở luồng nền.
    fn refresh(&mut self) {
        // id -> (đang chọn, lúc đó có thể hoàn tác?)
        let old_sel: HashMap<&str, (bool, bool)> = self.rows.iter().map(|r| (r.t.id, (r.selected, r.can_rollback(self.elevated)))).collect();
        self.rows = core::known_targets()
            .into_iter()
            .map(|t| {
                let status = core::status(&t);
                let admin_ok = !t.needs_admin || self.elevated;
                let prev = old_sel.get(t.id).copied();
                let selected = if matches!(status.link, Link::NotMoved) {
                    admin_ok && prev.map(|p| p.0).unwrap_or(true)
                } else if matches!(status.link, Link::Moved { dest_ok: true, .. }) {
                    // Hoàn tác là thao tác chủ động: chỉ giữ lại nếu trước đó đã được tick ở trạng thái "đã chuyển".
                    admin_ok && prev.is_some_and(|p| p.0 && p.1)
                } else {
                    false
                };
                Row { t, selected, status }
            })
            .collect();
        self.drives = core::fixed_drives();
        let pend: Vec<String> = self.rows.iter().filter(|r| core::pending_swap(&r.t)).map(|r| r.t.label.to_string()).collect();
        self.pending_boot = (!pend.is_empty()).then_some(pend);

        self.sizes.lock().unwrap().clear();
        self.scanning.store(true, Ordering::SeqCst);
        let jobs: Vec<(&'static str, Vec<PathBuf>)> = self
            .rows
            .iter()
            .filter_map(|r| match r.status.link {
                Link::NotMoved => Some((r.t.id, vec![r.t.path.clone()])),
                _ if r.status.old_exists => Some((r.t.id, r.t.old_paths())),
                _ => None,
            })
            .collect();
        let (sizes, scanning) = (self.sizes.clone(), self.scanning.clone());
        std::thread::spawn(move || {
            for (id, paths) in jobs {
                let (mut files, mut bytes) = (0u64, 0u64);
                for path in paths {
                    if let Ok(l) = core::list_tree(&path, None) {
                        files += l.files.len() as u64;
                        bytes += l.bytes();
                    }
                }
                sizes.lock().unwrap().insert(id, (files, bytes));
            }
            scanning.store(false, Ordering::SeqCst);
        });
    }

    fn running(&self) -> bool {
        self.shared.running.load(Ordering::SeqCst)
    }

    /// Có tác vụ đang chạy (kể cả hoạt ảnh demo) — dùng để quyết định hiển thị tốc độ.
    fn job_active(&self) -> bool {
        #[cfg(debug_assertions)]
        if let Some(t0) = self.demo_anim {
            return t0.elapsed().as_secs_f32() - 4.0 < 8.0;
        }
        self.running()
    }

    fn size_of(&self, id: &str) -> Option<(u64, u64)> {
        self.sizes.lock().unwrap().get(id).copied()
    }

    /// Các mục đã chuyển được tick để hoàn tác.
    fn rollback_rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.selected && r.can_rollback(self.elevated))
    }

    fn selected_rows(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.selected && matches!(r.status.link, Link::NotMoved))
    }

    /// Trả về lý do không thể bắt đầu (nếu có).
    fn validate(&self) -> Result<u64, String> {
        let vi = self.lang.vi();
        let dest = Path::new(self.dest.trim());
        let Some(dl) = core::drive_letter(dest) else {
            return Err(self.lang.t("Choose a destination folder on a drive (e.g. D:\\NVIDIA_Cache).", "Hãy chọn thư mục đích trên một ổ đĩa (vd. D:\\NVIDIA_Cache).").into());
        };
        let Some(drive) = self.drives.iter().find(|d| d.letter == dl) else {
            return Err(if vi { format!("Ổ {dl}: không phải ổ cứng cố định hoặc không tồn tại.") } else { format!("Drive {dl}: is not a fixed disk or does not exist.") });
        };
        let selected: Vec<&Row> = self.selected_rows().collect();
        if selected.is_empty() {
            return Err(self.lang.t("No folder selected to move.", "Chưa chọn thư mục nào để di chuyển.").into());
        }
        for r in &selected {
            if core::drive_letter(&r.t.path) == Some(dl) {
                return Err(if vi {
                    format!("Đích phải khác ổ với nguồn ({}).", r.t.path.display())
                } else {
                    format!("Destination must be on a different drive than the source ({}).", r.t.path.display())
                });
            }
        }
        if self.scanning.load(Ordering::SeqCst) {
            return Err(self.lang.t("Calculating sizes …", "Đang quét dung lượng …").into());
        }
        let need: u64 = selected.iter().filter_map(|r| self.size_of(r.t.id)).map(|s| s.1).sum();
        if need + MARGIN > drive.free {
            return Err(if vi {
                format!("Ổ {dl}: không đủ chỗ trống (cần {}, còn {}).", human(need + MARGIN), human(drive.free))
            } else {
                format!("Drive {dl}: not enough free space (need {}, have {}).", human(need + MARGIN), human(drive.free))
            });
        }
        Ok(need)
    }

    fn start_migrate(&mut self) {
        let targets: Vec<Target> = self.selected_rows().map(|r| r.t.clone()).collect();
        let dest = PathBuf::from(self.dest.trim());
        self.spawn_job(move |sh| core::run_migrate(targets, dest, sh));
    }

    fn start_prepare_boot(&mut self) {
        let targets: Vec<Target> = self.selected_rows().filter(|r| !core::pending_swap(&r.t)).map(|r| r.t.clone()).collect();
        let dest = PathBuf::from(self.dest.trim());
        self.spawn_job(move |sh| core::run_prepare_boot(targets, dest, sh));
    }

    fn start_delete(&mut self) {
        let targets: Vec<Target> = self.rows.iter().filter(|r| core::can_delete_old(&r.t)).map(|r| r.t.clone()).collect();
        self.spawn_job(move |sh| core::run_delete_old(targets, sh));
    }

    /// Mở hộp xoá và kiểm tra nền xem còn file nào chưa có ở đích.
    fn open_delete_dialog(&mut self) {
        self.confirm_delete = true;
        *self.unsynced.lock().unwrap() = None;
        let targets: Vec<Target> = self.rows.iter().filter(|r| core::can_delete_old(&r.t)).map(|r| r.t.clone()).collect();
        let out = self.unsynced.clone();
        std::thread::spawn(move || {
            let mut res = Vec::new();
            for t in targets {
                if let Ok(files) = core::find_unsynced(&t) {
                    if !files.is_empty() {
                        res.push(Unsynced {
                            label: t.label,
                            count: files.len(),
                            bytes: files.iter().map(|f| f.len).sum(),
                            samples: files.iter().take(3).map(|f| f.rel.display().to_string()).collect(),
                        });
                    }
                }
            }
            *out.lock().unwrap() = Some(res);
        });
    }

    fn start_retry(&mut self) {
        let targets: Vec<Target> = self.rows.iter().filter(|r| core::can_delete_old(&r.t)).map(|r| r.t.clone()).collect();
        self.spawn_job(move |sh| core::run_retry_unsynced(targets, sh));
    }

    fn start_restore(&mut self) {
        let targets: Vec<Target> = self.rollback_rows().filter(|r| core::can_restore(&r.t)).map(|r| r.t.clone()).collect();
        self.spawn_job(move |sh| core::run_restore(targets, sh));
    }

    fn spawn_job(&mut self, job: impl FnOnce(&Shared) + Send + 'static) {
        #[cfg(debug_assertions)]
        if self.demo {
            return; // demo: không chạy tác vụ thật
        }
        let sh = self.shared.clone();
        sh.running.store(true, Ordering::SeqCst);
        self.started = Some(Instant::now());
        std::thread::spawn(move || job(&sh));
    }

    // ───────────── Trình bày ─────────────

    fn row_view(&self, r: &Row) -> RowView {
        let lang = self.lang;
        let old_detail = r.status.old_exists.then(|| match self.size_of(r.t.id) {
            Some(s) => format!("{} {} {}", lang.t("Old copy", "Còn bản cũ"), human(s.1), lang.t("on source drive", "trên ổ gốc")),
            None => lang.t("Old copy remains on source drive", "Còn bản cũ trên ổ gốc").to_string(),
        });
        let planned = || {
            let d = self.dest.trim();
            (!d.is_empty()).then(|| (format!("{} {}", lang.t("→ planned:", "→ dự kiến:"), core::dest_for(Path::new(d), &r.t).display()), MUTED))
        };
        let (label, note) = (core_text(lang, r.t.label), core_text(lang, r.t.note));
        let (status, color, detail, target) = match &r.status.link {
            Link::NotMoved => {
                let pending = self.pending_boot.as_ref().is_some_and(|l| l.iter().any(|x| x == r.t.label));
                let size = self.size_of(r.t.id).map(|(f, b)| format!("{} · {f} {}", human(b), lang.t("files", "file")));
                let st = if pending { lang.t("Waiting for restart", "Chờ khởi động lại") } else { lang.t("Not moved", "Chưa di chuyển") };
                (st.to_string(), WARNING, size, planned())
            }
            Link::Moved { dest, dest_ok: true } => (lang.t("Moved", "Đã chuyển").to_string(), SUCCESS, old_detail, Some((format!("→ {}", dest.display()), SUCCESS))),
            Link::Moved { dest, dest_ok: false } => (lang.t("Destination unreachable", "Đích không truy cập được").to_string(), DANGER, old_detail, Some((format!("→ {}", dest.display()), DANGER))),
            Link::Missing => (lang.t("Source folder missing", "Không còn thư mục gốc").to_string(), DANGER, old_detail, None),
        };
        RowView { label, note, status, color, detail, target }
    }

    fn ui_header(&mut self, ui: &mut egui::Ui, w: f32) {
        let lang = self.lang;
        let (elevated, need_admin_note) = (self.elevated, self.rows.iter().any(|r| r.t.needs_admin));
        let mut new_lang = None;
        let mut relaunch = false;
        let (status, color) = if elevated {
            (lang.t("Administrator", "Quyền Administrator"), SUCCESS)
        } else {
            (lang.t("No Admin rights", "Chưa có quyền Admin"), WARNING)
        };
        let note = lang.t("Some items (ProgramData) need Admin rights and are locked.", "Một số mục (ProgramData) cần quyền Admin và đang bị khoá.");
        let relaunch_text = lang.t("Run as Administrator", "Chạy lại với quyền Admin");

        // Bộ chuyển ngôn ngữ EN | VI (nút đang chọn tô sáng)
        let lang_switch = |ui: &mut egui::Ui, new_lang: &mut Option<Lang>| {
            for l in [Lang::Vi, Lang::En] {
                // thêm theo thứ tự đảo vì đang ở layout phải→trái
                let kind = if l == lang { Kind::Primary } else { Kind::Secondary };
                if ui::button(ui, kind, Icon::None, l.code(), true, false, true).clicked() {
                    *new_lang = Some(l);
                }
            }
        };

        ui.horizontal(|ui| {
            if let Some(tex) = &self.logo {
                ui.add(egui::Image::new((tex.id(), vec2(48.0, 48.0))));
            }
            ui.add_space(4.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.label(RichText::new("NVIDIA Cache Mover").heading().color(FG));
                ui.label(ui::muted(&format!("{}  ·  v{}", lang.t("Manage where GPU caches are stored and free up drive C:.", "Quản lý vị trí lưu cache GPU và giải phóng ổ C."), env!("CARGO_PKG_VERSION")), 14.0));
            });
            if w >= 780.0 {
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    rtl_row(ui, 26.0, |ui| {
                        ui.add_space(2.0);
                        lang_switch(ui, &mut new_lang);
                        ui.add_space(10.0);
                        ui.label(RichText::new(status).size(12.0).color(color));
                        ui::dot(ui, color);
                    });
                    if !elevated {
                        rtl_row(ui, 30.0, |ui| {
                            ui.add_space(2.0);
                            relaunch = ui::button(ui, Kind::Secondary, Icon::None, relaunch_text, true, false, true).clicked();
                        });
                        if need_admin_note {
                            rtl_row(ui, 16.0, |ui| {
                                ui.add_space(2.0);
                                ui.label(RichText::new(note).size(12.0).color(WARNING));
                            });
                        }
                    }
                });
            }
        });
        if w < 780.0 {
            ui.horizontal_wrapped(|ui| {
                ui::dot(ui, color);
                ui.label(RichText::new(status).size(12.0).color(color));
                ui.add_space(8.0);
                for l in [Lang::En, Lang::Vi] {
                    let kind = if l == lang { Kind::Primary } else { Kind::Secondary };
                    if ui::button(ui, kind, Icon::None, l.code(), true, false, true).clicked() {
                        new_lang = Some(l);
                    }
                }
            });
            if !elevated {
                relaunch = ui::button(ui, Kind::Secondary, Icon::None, relaunch_text, true, false, true).clicked();
                if need_admin_note {
                    ui.label(RichText::new(note).size(12.0).color(WARNING));
                }
            }
        }
        if let Some(l) = new_lang {
            self.lang = l;
        }
        if relaunch && core::relaunch_as_admin().is_ok() {
            std::process::exit(0);
        }
    }

    /// Tiến trình đặt trên cùng: tên giai đoạn, %, thanh, số liệu và log gọn.
    fn ui_progress(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let active = self.job_active();
        let sh = &self.shared;
        let (done, total) = (sh.bytes_done.load(Ordering::Relaxed), sh.bytes_total.load(Ordering::Relaxed));
        let (fdone, ftotal) = (sh.files_done.load(Ordering::Relaxed), sh.files_total.load(Ordering::Relaxed));
        let frac = if total > 0 { done as f32 / total as f32 } else if ftotal > 0 { fdone as f32 / ftotal as f32 } else { 0.0 };
        let stage = core_text(lang, &sh.stage.lock().unwrap());
        let elapsed = self.started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
        let detail = if total > 0 || ftotal > 0 {
            // Xong/đang nghỉ thì tốc độ về 0 (không tính tiếp theo thời gian trôi).
            let speed = if active && elapsed > 1.0 { done as f64 / elapsed } else { 0.0 };
            let eta = if speed > 0.0 && total > done { format!(" · {} ~{}", lang.t("remaining", "còn"), fmt_secs(lang, ((total - done) as f64 / speed) as u64)) } else { String::new() };
            format!("{} / {}  ·  {fdone}/{ftotal} {}  ·  {}/s{eta}", human(done), human(total), lang.t("files", "file"), human(speed as u64))
        } else {
            lang.t("Idle — no task running", "Chờ tác vụ").to_string()
        };
        let log: Vec<String> = sh.log.lock().unwrap().iter().map(|l| core_text(lang, l)).collect();

        ui::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.horizontal(|ui| {
                ui.label(ui::semibold(if stage.is_empty() { lang.t("Ready", "Sẵn sàng") } else { &stage }, 14.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(ui::semibold(format!("{}%", (frac.clamp(0.0, 1.0) * 100.0).round() as u32), 14.0));
                    ui.add_space(8.0);
                    ui.label(ui::muted(&detail, 12.0));
                });
            });
            ui::track(ui, frac, 8.0);
            if !log.is_empty() {
                egui::ScrollArea::vertical().max_height(52.0).stick_to_bottom(true).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for line in &log {
                        ui::log_line(ui, line);
                    }
                });
            }
        });
    }

    fn ui_dest(&mut self, ui: &mut egui::Ui) {
        let busy = self.running();
        let lang = self.lang;
        let sys = core::drive_letter(Path::new(&std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())));
        let tile_drives: Vec<Drive> = self.drives.iter().filter(|d| Some(d.letter) != sys).cloned().collect();
        let title = lang.t("Destination folder", "Thư mục đích");
        let mut picked: Option<char> = None;
        let mut pick = false;
        ui::card(ui, |ui| {
            let inner = ui.available_width();
            let wide = inner >= 860.0;
            let left_w = if wide { inner * 0.5 - 8.0 } else { inner };
            let draw_input = |ui: &mut egui::Ui, dest: &mut String, pick: &mut bool| {
                let btn_w = 150.0;
                ui.horizontal(|ui| {
                    ui::path_input(ui, dest, (left_w - btn_w - 8.0).max(120.0), !busy);
                    *pick = ui::button(ui, Kind::Secondary, Icon::None, lang.t("Browse…", "Chọn thư mục…"), !busy, false, false).clicked();
                });
            };
            let draw_tiles = |ui: &mut egui::Ui, dest: &str, picked: &mut Option<char>, tile_w: f32| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                    for d in &tile_drives {
                        let active = dest.trim().to_ascii_uppercase().starts_with(&format!("{}:", d.letter));
                        let free = format!("{} {} / {}", human(d.free), lang.t("free", "trống"), human(d.total));
                        let used = if d.total > 0 { 1.0 - d.free as f32 / d.total as f32 } else { 0.0 };
                        if ui::drive_tile(ui, tile_w, active, !busy, d.letter, &free, used).clicked() {
                            *picked = Some(d.letter);
                        }
                    }
                });
            };
            if wide {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        ui.label(ui::semibold(title, 15.0));
                        draw_input(ui, &mut self.dest, &mut pick);
                    });
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        draw_tiles(ui, &self.dest, &mut picked, 210.0);
                    });
                });
            } else {
                ui.label(ui::semibold(title, 15.0));
                draw_input(ui, &mut self.dest, &mut pick);
                draw_tiles(ui, &self.dest, &mut picked, inner.min(310.0));
            }
        });
        if pick {
            if let Some(p) = rfd::FileDialog::new().pick_folder() {
                self.dest = p.join("NVIDIA_Cache").display().to_string();
            }
        }
        if let Some(l) = picked {
            self.dest = format!("{l}:\\NVIDIA_Cache");
        }
    }

    /// Danh sách thư mục cache dạng lưới 2 cột (1 cột khi quá hẹp).
    fn ui_targets(&mut self, ui: &mut egui::Ui) {
        let busy = self.running();
        let elevated = self.elevated;
        let lang = self.lang;
        let views: Vec<RowView> = self.rows.iter().map(|r| self.row_view(r)).collect();
        let count = self.rows.len();
        let scanning = self.scanning.load(Ordering::SeqCst);
        let mut rescan = false;

        ui::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(ui::semibold(lang.t("Cache folders", "Thư mục cache"), 15.0));
                    ui.horizontal(|ui| {
                        if scanning {
                            ui.add(egui::Spinner::new().size(12.0).color(ACCENT));
                        }
                        let n = if lang.vi() { format!("{count} thư mục được phát hiện") } else { format!("{count} folder(s) detected") };
                        let n = if scanning { format!("{n} · {}", lang.t("calculating sizes …", "đang tính dung lượng …")) } else { n };
                        ui.label(ui::muted(n, 12.0));
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    rescan = ui::button(ui, Kind::Secondary, Icon::Refresh, lang.t("Rescan", "Quét lại"), !busy, false, true).clicked();
                });
            });
            ui.add_space(4.0);
            if self.rows.is_empty() {
                ui.label(lang.t("No NVIDIA cache found.", "Không tìm thấy cache NVIDIA nào."));
            }
            let gap = 10.0;
            let avail = ui.available_width();
            let cols = if avail >= 520.0 { 2 } else { 1 };
            let col_w = (avail - gap * (cols as f32 - 1.0)) / cols as f32;
            let idx: Vec<usize> = (0..self.rows.len()).collect();
            for chunk in idx.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for &i in chunk {
                        let v = &views[i];
                        let r = &mut self.rows[i];
                        let eligible = (matches!(r.status.link, Link::NotMoved) && (!r.t.needs_admin || elevated)) || r.can_rollback(elevated);
                        if !eligible {
                            r.selected = false;
                        }
                        ui.vertical(|ui| {
                            ui.set_width(col_w);
                            Frame::new().fill(RAISED).stroke(Stroke::new(1.0, BORDER)).corner_radius(10).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                                ui.set_width(col_w - 26.0);
                                ui.set_min_height(72.0);
                                ui.spacing_mut().item_spacing = vec2(8.0, 3.0);
                                ui.horizontal(|ui| {
                                    ui::check_box(ui, &mut r.selected, eligible && !busy, &v.label);
                                    ui.label(ui::semibold(&v.label, 14.0));
                                    if r.t.needs_admin {
                                        Frame::new().stroke(Stroke::new(1.0, WARNING.gamma_multiply(0.6))).corner_radius(4).inner_margin(Margin::symmetric(5, 1)).show(ui, |ui| {
                                            ui.label(RichText::new(lang.t("Admin required", "Cần quyền Admin")).size(10.0).color(WARNING));
                                        });
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(&v.status).size(12.0).color(v.color).strong());
                                        ui::dot(ui, v.color);
                                    });
                                });
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let detail_w = if v.detail.is_some() { (ui.available_width() * 0.45).min(190.0) } else { 0.0 };
                                    let note_w = ui.available_width() - detail_w - 6.0;
                                    ui.allocate_ui_with_layout(vec2(note_w.max(40.0), 16.0), Layout::left_to_right(Align::Center), |ui| {
                                        ui.add(egui::Label::new(ui::muted(&v.note, 11.0)).truncate()).on_hover_text(&v.note);
                                    });
                                    if let Some(d) = &v.detail {
                                        ui.allocate_ui_with_layout(vec2(detail_w, 16.0), Layout::right_to_left(Align::Center), |ui| {
                                            ui.add(egui::Label::new(ui::muted(d, 11.0)).truncate()).on_hover_text(d);
                                        });
                                    }
                                });
                                let src = r.t.path.display().to_string();
                                ui.add(egui::Label::new(ui::mono(&src, Color32::from_rgb(0x9b, 0xa9, 0xa0))).truncate()).on_hover_text(&src);
                                if let Some((t, c)) = &v.target {
                                    ui.add(egui::Label::new(ui::mono(t, *c)).truncate()).on_hover_text(t);
                                }
                            });
                        });
                    }
                });
                ui.add_space(0.0);
            }
        });
        if rescan {
            self.refresh();
        }
    }

    fn ui_actions(&mut self, ui: &mut egui::Ui) {
        let busy = self.running();
        let lang = self.lang;
        let check = self.validate();
        let deletable: Vec<&Row> = self.rows.iter().filter(|r| core::can_delete_old(&r.t)).collect();
        let del_bytes: u64 = deletable.iter().filter_map(|r| self.size_of(r.t.id)).map(|s| s.1).sum();
        let del_count = deletable.len();
        let restorable = self.rollback_rows().count();

        ui::card(ui, |ui| {
            ui.label(ui::semibold(lang.t("Actions", "Thực hiện"), 15.0));
            ui.spacing_mut().item_spacing.y = 8.0;
            if ui::button(ui, Kind::Primary, Icon::Play, lang.t("Start moving", "Bắt đầu di chuyển"), !busy && check.is_ok(), true, false).clicked() {
                self.start_migrate();
            }
            let can_boot = !busy && check.is_ok() && self.elevated;
            let tip = lang.t(
                "Use when files are locked (explorer, G HUB… hold files). Copies now, then asks Windows to rename + link at the earliest boot stage (before any app). Requires Admin, then RESTART the PC.",
                "Dùng khi có file bị khoá (explorer, G HUB… giữ file). Chép sẵn ngay bây giờ, rồi nhờ Windows đổi tên + gắn liên kết ở giai đoạn boot sớm nhất (trước mọi ứng dụng). Cần quyền Admin, sau đó RESTART máy.",
            );
            if ui::button(ui, Kind::Secondary, Icon::Power, lang.t("Finish on restart", "Hoàn tất khi khởi động lại"), can_boot, true, false).on_hover_text(tip).clicked() {
                self.start_prepare_boot();
            }
            let del_label = if del_count > 0 && del_bytes > 0 {
                format!("{} ({})", lang.t("Delete old cache on C:", "Xoá cache cũ trên ổ C"), human(del_bytes))
            } else {
                lang.t("Delete old cache on C:", "Xoá cache cũ trên ổ C").to_string()
            };
            if ui::button(ui, Kind::Danger, Icon::Trash, &del_label, !busy && del_count > 0, true, false).clicked() {
                self.open_delete_dialog();
            }
            if ui::button(ui, Kind::Secondary, Icon::Undo, lang.t("Roll back selected to C:", "Hoàn tác mục đã chọn về ổ C"), !busy && restorable > 0, true, false).clicked() {
                self.confirm_restore = true;
            }
            if busy && ui::button(ui, Kind::Danger, Icon::Stop, lang.t("Cancel", "Huỷ"), true, true, false).clicked() {
                self.shared.cancel.store(true, Ordering::SeqCst);
            }
            ui.add_space(2.0);
            if let Some(list) = self.pending_boot.clone() {
                let msg = if lang.vi() {
                    format!("Đã đăng ký đổi sang ổ đích ở lần khởi động tới: {}. Hãy RESTART máy.", list.join(", "))
                } else {
                    format!("Registered to switch to the destination at next boot: {}. RESTART the PC.", list.join(", "))
                };
                ui.label(RichText::new(msg).size(12.0).color(WARNING));
            }
            match &check {
                Err(msg) if !busy => {
                    ui.label(RichText::new(msg).size(12.0).color(WARNING));
                }
                Ok(need) if !busy => {
                    let msg = if lang.vi() { format!("Sẽ chuyển khoảng {} sang {}", human(*need), self.dest.trim()) } else { format!("About {} will be moved to {}", human(*need), self.dest.trim()) };
                    ui.label(ui::muted(msg, 12.0));
                }
                _ => {}
            }
            if del_count == 0 && !busy {
                ui.label(ui::muted(lang.t("Delete is enabled only after the move finishes and the link works.", "Nút xoá chỉ bật sau khi di chuyển xong và liên kết ở ổ đích hoạt động."), 11.0));
            }
        });
    }

    fn ui_confirm_restore(&mut self, ctx: &egui::Context) {
        if !self.confirm_restore {
            return;
        }
        let lang = self.lang;
        let rows: Vec<String> = self
            .rows
            .iter()
            .filter(|r| r.selected && core::can_restore(&r.t) && r.can_rollback(self.elevated))
            .map(|r| format!("• {} ({})", core_text(lang, r.t.label), r.t.path.display()))
            .collect();
        dialog(ctx, lang.t("Confirm rollback", "Xác nhận hoàn tác")).show(ctx, |ui| {
            ui.label(lang.t("The cache is copied back to the source drive, the link is removed, then the matching data on the destination is deleted.", "Cache sẽ được chép ngược về ổ gốc, gỡ liên kết, rồi xoá dữ liệu tương ứng ở ổ đích."));
            ui.label(lang.t("The .cm_old copy (if any) is reused, so only changes are copied. Enough free space is needed on the source drive.", "Bản .cm_old (nếu còn) được dùng lại nên chỉ chép phần thay đổi. Cần đủ chỗ trống trên ổ gốc."));
            ui::h_line(ui);
            for l in &rows {
                ui.label(l);
            }
            ui::h_line(ui);
            ui.horizontal(|ui| {
                if ui::button(ui, Kind::Danger, Icon::Undo, lang.t("Roll back", "Hoàn tác"), true, false, false).clicked() {
                    self.confirm_restore = false;
                    self.start_restore();
                }
                if ui::button(ui, Kind::Secondary, Icon::None, lang.t("Cancel", "Huỷ bỏ"), true, false, false).clicked() {
                    self.confirm_restore = false;
                }
            });
        });
    }

    /// Hộp hỏi khởi động lại sau khi đã đăng ký đổi tên lúc boot. "Restart now" chỉ bật khi đã tick xác nhận lưu công việc.
    fn ui_restart_prompt(&mut self, ctx: &egui::Context) {
        if !self.restart_prompt {
            return;
        }
        let lang = self.lang;
        let list = self.pending_boot.clone().map(|l| l.join(", ")).unwrap_or_default();
        dialog(ctx, lang.t("Restart required", "Cần khởi động lại")).show(ctx, |ui| {
            ui.label(if lang.vi() {
                format!("Đã chuẩn bị xong: {list}. Windows phải khởi động lại để hoàn tất chuyển sang ổ đích.")
            } else {
                format!("Prepared: {list}. Windows must restart to finish switching to the destination drive.")
            });
            ui.label(RichText::new(lang.t("\"Restart now\" FORCES a restart: every open app is closed immediately and unsaved work is lost.", "\"Khởi động lại ngay\" sẽ ÉP khởi động lại: mọi ứng dụng đang mở bị đóng ngay và công việc chưa lưu sẽ mất.")).color(WARNING));
            ui::h_line(ui);
            let label = lang.t("I have saved all my work and sessions", "Tôi đã lưu mọi công việc và phiên làm việc");
            ui.horizontal(|ui| {
                ui::check_box(ui, &mut self.restart_saved, true, label);
                ui.label(label);
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui::button(ui, Kind::Danger, Icon::Power, lang.t("Restart now", "Khởi động lại ngay"), self.restart_saved, false, false).clicked() {
                    self.restart_prompt = false;
                    #[cfg(debug_assertions)]
                    if self.demo {
                        return; // demo: không bao giờ khởi động lại thật
                    }
                    if let Err(e) = core::restart_now() {
                        self.shared.log(format!("✘ {e}"));
                    }
                }
                if ui::button(ui, Kind::Secondary, Icon::None, lang.t("Restart later", "Để sau"), true, false, false).clicked() {
                    self.restart_prompt = false;
                }
            });
        });
    }

    /// Hộp Donate: chỉ mở khi người dùng chủ động bấm; nút mở Ko-fi bằng trình duyệt ngoài, không mở khoá gì.
    fn ui_donate(&mut self, ctx: &egui::Context) {
        if !self.donate_open {
            return;
        }
        let lang = self.lang;
        dialog(ctx, lang.t("Support NVIDIA Cache Mover", "Ủng hộ NVIDIA Cache Mover")).show(ctx, |ui| {
            ui.label(lang.t(
                "NVIDIA Cache Mover is free and open source. If it saved you time or disk space, you can support its development with a voluntary donation on Ko-fi.",
                "NVIDIA Cache Mover miễn phí và mã nguồn mở. Nếu app giúp bạn tiết kiệm thời gian hoặc dung lượng ổ đĩa, bạn có thể ủng hộ tác giả bằng một khoản donate tự nguyện trên Ko-fi.",
            ));
            ui.label(ui::muted(lang.t("Donating is optional and does not unlock anything. The page opens in your web browser.", "Donate hoàn toàn tự nguyện và không mở khoá thêm gì. Trang sẽ mở trong trình duyệt web của bạn."), 12.0));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui::button(ui, Kind::Primary, Icon::None, lang.t("Open Ko-fi", "Mở Ko-fi"), true, false, false).clicked() {
                    self.donate_open = false;
                    #[cfg(debug_assertions)]
                    if self.demo {
                        return;
                    }
                    if let Err(e) = core::open_url("https://ko-fi.com/akim86") {
                        self.shared.log(format!("✘ {e}"));
                    }
                }
                if ui::button(ui, Kind::Secondary, Icon::None, lang.t("Close", "Đóng"), true, false, false).clicked() {
                    self.donate_open = false;
                }
            });
        });
    }

    fn ui_confirm_delete(&mut self, ctx: &egui::Context) {
        if !self.confirm_delete {
            return;
        }
        let lang = self.lang;
        let rows: Vec<(String, String, u64)> = self
            .rows
            .iter()
            .filter(|r| core::can_delete_old(&r.t))
            .map(|r| (core_text(lang, r.t.label), r.t.old_paths().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", "), self.size_of(r.t.id).map(|s| s.1).unwrap_or(0)))
            .collect();
        dialog(ctx, lang.t("Confirm deleting old cache", "Xác nhận xoá cache cũ")).show(ctx, |ui| {
            ui.label(lang.t("These folders on the source drive will be PERMANENTLY deleted (not sent to the Recycle Bin).", "Các thư mục sau trên ổ gốc sẽ bị xoá VĨNH VIỄN (không vào Thùng rác)."));
            ui.label(lang.t("Data on the destination drive is kept and apps keep using it.", "Dữ liệu ở ổ đích được giữ nguyên và ứng dụng tiếp tục dùng nó."));
            ui::h_line(ui);
            for (label, path, bytes) in &rows {
                ui.label(format!("• {label} — {} ({path})", human(*bytes)));
            }
            ui::h_line(ui);
            ui.label(RichText::new(lang.t("Try opening a few games / the NVIDIA App first to make sure everything works normally.", "Hãy thử mở vài game / NVIDIA App trước để chắc chắn mọi thứ hoạt động bình thường.")).color(WARNING));

            let unsynced = self.unsynced.lock().unwrap();
            let mut retry = false;
            let mut delete = false;
            match unsynced.as_ref() {
                None => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                        ui.label(lang.t("Checking for files not yet copied to the destination …", "Đang kiểm tra file chưa được chép sang ổ đích …"));
                    });
                }
                Some(list) if !list.is_empty() => {
                    ui::h_line(ui);
                    ui.label(RichText::new(lang.t("Files in the old copy are NOT on the destination (locked while copying). Deleting loses them permanently:", "Còn file trong bản cũ CHƯA có ở ổ đích (đã bị khoá lúc chép). Xoá sẽ mất chúng vĩnh viễn:")).color(DANGER));
                    for u in list {
                        let line = if lang.vi() {
                            format!("• {}: {} file, {} — vd. {}", core_text(lang, u.label), u.count, human(u.bytes), u.samples.join(", "))
                        } else {
                            format!("• {}: {} file(s), {} — e.g. {}", core_text(lang, u.label), u.count, human(u.bytes), u.samples.join(", "))
                        };
                        ui.label(line);
                    }
                    ui.label(ui::muted(lang.t("Close games / the NVIDIA App, then press \"Retry copy\" to copy the rest before deleting.", "Đóng game / NVIDIA App rồi bấm \"Thử chép lại\" để chép nốt trước khi xoá."), 12.0));
                }
                Some(_) => {
                    ui.label(RichText::new(lang.t("Every file in the old copy already exists on the destination.", "Mọi file trong bản cũ đều đã có ở ổ đích.")).color(SUCCESS));
                }
            }
            let has_missing = unsynced.as_ref().is_some_and(|l| !l.is_empty());
            let ready = unsynced.is_some();
            drop(unsynced);
            ui.horizontal_wrapped(|ui| {
                if has_missing && ui::button(ui, Kind::Primary, Icon::Refresh, lang.t("Retry copy", "Thử chép lại"), true, false, false).clicked() {
                    retry = true;
                }
                let label = match (has_missing, lang.vi()) {
                    (true, true) => "Vẫn xoá",
                    (true, false) => "Delete anyway",
                    (false, true) => "Xoá",
                    (false, false) => "Delete",
                };
                if ui::button(ui, Kind::Danger, Icon::Trash, label, ready, false, false).clicked() {
                    delete = true;
                }
                if ui::button(ui, Kind::Secondary, Icon::None, lang.t("Later", "Để sau"), true, false, false).clicked() {
                    self.confirm_delete = false;
                }
            });
            if retry {
                self.confirm_delete = false;
                self.start_retry();
            }
            if delete {
                self.confirm_delete = false;
                self.start_delete();
            }
        });
    }
}

/// Cửa sổ hộp thoại có style thống nhất, co theo chiều rộng cửa sổ chính.
fn dialog<'a>(ctx: &egui::Context, title: &'a str) -> egui::Window<'a> {
    let max_w = (ctx.screen_rect().width() - 32.0).clamp(280.0, 560.0);
    egui::Window::new(ui::semibold(title, 15.0))
        .collapsible(false)
        .resizable(false)
        .max_width(max_w)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(Frame::window(&ctx.style()).inner_margin(Margin::same(18)))
}

fn fmt_secs(lang: Lang, s: u64) -> String {
    let (h, m, sec) = if lang.vi() { ("g", "p", "s") } else { ("h", "m", "s") };
    if s >= 3600 { format!("{}{h} {}{m}", s / 3600, (s % 3600) / 60) } else if s >= 60 { format!("{}{m} {}{sec}", s / 60, s % 60) } else { format!("{s}{sec}") }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        if let Some(p) = self.demo_ppp {
            ctx.set_pixels_per_point(p);
        }
        #[cfg(debug_assertions)]
        self.demo_tick(ctx);
        let running = self.running();
        if running {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.was_running && !running {
            self.refresh(); // job vừa xong: cập nhật trạng thái & dung lượng
            if self.shared.boot_ready.swap(false, Ordering::SeqCst) && !self.shared.cancel.load(Ordering::SeqCst) {
                self.restart_prompt = true;
                self.restart_saved = false;
            }
        }
        self.was_running = running;

        let side = if ctx.screen_rect().width() < NARROW { 16 } else { 28 };
        // Footer cố định ở đáy, luôn hiện kể cả khi nội dung phải cuộn.
        egui::TopBottomPanel::bottom("footer").frame(Frame::new().fill(ui::BG).inner_margin(Margin::symmetric(8, 6))).show_separator_line(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(ui::muted("© 2026 KimiseVN · MIT License", 11.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui::button(ui, Kind::Secondary, Icon::None, self.lang.t("Donate", "Ủng hộ"), true, false, false).clicked() {
                        self.donate_open = true;
                    }
                });
            });
        });
        egui::CentralPanel::default().frame(Frame::new().fill(ui::BG).inner_margin(Margin::symmetric(side, 16))).show(ctx, |ui| {
            // Cuộn chỉ là dự phòng khi cửa sổ quá nhỏ; ở kích thước mặc định mọi thứ vừa khít.
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let avail = ui.available_width();
                let w = avail.min(1180.0);
                let pad = ((avail - w) / 2.0).max(0.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    ui.vertical(|ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing.y = 12.0;
                        self.ui_header(ui, w);
                        self.ui_progress(ui);
                        self.ui_dest(ui);
                        if w < NARROW {
                            self.ui_targets(ui);
                            self.ui_actions(ui);
                        } else {
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 0.0;
                                ui.vertical(|ui| {
                                    ui.set_width(w - SIDE_W - GAP);
                                    self.ui_targets(ui);
                                });
                                ui.add_space(GAP);
                                ui.vertical(|ui| {
                                    ui.set_width(SIDE_W);
                                    self.ui_actions(ui);
                                });
                            });
                        }
                    });
                });
            });
        });
        self.ui_confirm_delete(ctx);
        self.ui_confirm_restore(ctx);
        self.ui_restart_prompt(ctx);
        self.ui_donate(ctx);
    }
}

fn main() -> eframe::Result {
    // Chế độ tác vụ khởi động: không GUI.
    if std::env::args().any(|a| a == "--finish-junction") {
        core::finish_junction();
        return Ok(());
    }
    core::cleanup_legacy_boot_task();

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon256.png")).ok();
    let mut viewport = egui::ViewportBuilder::default().with_inner_size([1180.0, 850.0]).with_min_inner_size([560.0, 520.0]);
    if let Some(i) = &icon {
        viewport = viewport.with_icon(Arc::new(i.clone()));
    }
    eframe::run_native(
        "NVIDIA Cache Mover",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(move |cc| {
            ui::setup_fonts(&cc.egui_ctx);
            ui::apply_theme(&cc.egui_ctx);
            let logo = icon.as_ref().map(|i| {
                cc.egui_ctx.load_texture(
                    "logo",
                    egui::ColorImage::from_rgba_unmultiplied([i.width as usize, i.height as usize], &i.rgba),
                    egui::TextureOptions::LINEAR,
                )
            });
            Ok(Box::new(App::new(logo)))
        }),
    )
}
