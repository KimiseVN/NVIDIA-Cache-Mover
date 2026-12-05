//! Song ngữ EN / VI. Chuỗi do `core.rs` sinh ra (log, stage, ghi chú) vẫn là tiếng Việt;
//! khi hiển thị ở chế độ EN chúng được dịch tại đây nên core không phải sửa.

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Vi,
}

impl Lang {
    pub fn vi(self) -> bool {
        self == Lang::Vi
    }
    /// Chọn chuỗi theo ngôn ngữ.
    pub fn t<'a>(self, en: &'a str, vi: &'a str) -> &'a str {
        if self.vi() { vi } else { en }
    }
    pub fn code(self) -> &'static str {
        if self.vi() { "VI" } else { "EN" }
    }
}

/// (tiếng Việt, tiếng Anh) — cụm dài đặt trước để thay thế đúng.
const CORE: &[(&str, &str)] = &[
    // ghi chú / nhãn thư mục
    ("Shader cache DirectX của Windows (GPU NVIDIA dùng chung)", "Windows DirectX shader cache (shared with NVIDIA GPUs)"),
    ("Shader cache DirectX (game)", "DirectX shader cache (games)"),
    ("Shader cache OpenGL / Vulkan", "OpenGL / Vulkan shader cache"),
    ("Cache CUDA / compute", "CUDA / compute cache"),
    ("Model DLSS / NGX đã tải", "Downloaded DLSS / NGX models"),
    ("Cache cũ của driver", "Legacy driver cache"),
    ("File cài driver đã tải", "Downloaded driver installers"),
    ("Driver đã giải nén khi cài", "Drivers extracted during install"),
    ("(người dùng)", "(user)"),
    ("(hệ thống)", "(system)"),
    ("Kiểm tra thất bại, thiếu hoặc sai kích thước:", "Verification failed, missing or wrong size:"),
    ("Kiểm tra thất bại:", "Verification failed:"),
    // stage
    ("Đang sao chép", "Copying"),
    ("Đồng bộ thay đổi cuối", "Final sync of"),
    ("Kiểm tra", "Verifying"),
    ("Tạo liên kết", "Creating link for"),
    ("Đang quét thư mục nguồn", "Scanning source folders"),
    ("Đang tìm file chưa được chép", "Looking for files not yet copied"),
    ("Đang chép lại file còn thiếu của", "Re-copying missing files of"),
    ("Đang quét bản cũ", "Scanning old copies"),
    ("Đang xoá bản cũ", "Deleting old copy of"),
    ("Đang quét ổ đích", "Scanning destination drive"),
    ("Đang chép", "Copying"),
    ("về ổ gốc", "back to source drive"),
    ("Gỡ liên kết", "Removing link for"),
    ("Xoá dữ liệu cũ ở ổ đích", "Deleting old data on destination"),
    ("Hoàn tất", "Done"),
    // log
    ("Bỏ qua (đang bị khoá):", "Skipped (locked):"),
    ("Bỏ qua", "Skipped"),
    ("(không phải thư mục thật)", "(not a real folder)"),
    ("(chưa có liên kết hoạt động)", "(no active link)"),
    ("không quét được", "cannot scan"),
    ("Đã huỷ. Thư mục gốc trên ổ C vẫn nguyên vẹn.", "Cancelled. The original folder on C: is untouched."),
    ("Đã huỷ. Liên kết vẫn hoạt động, dữ liệu ở ổ đích còn nguyên.", "Cancelled. The link still works and the data on the destination is intact."),
    ("Đã huỷ", "Cancelled"),
    ("đã chép sẵn sang", "pre-copied to"),
    ("file bị khoá không được chép (vẫn nằm trong bản cũ, chỉ là cache nên sẽ tự tạo lại).", "locked file(s) not copied (kept in the old copy; it is only cache and will be regenerated)."),
    ("đã chép đủ", "copied all"),
    ("file từ", "file(s) from"),
    ("file vẫn bị khoá — đóng ứng dụng đang dùng rồi thử lại", "file(s) still locked — close the apps using them and retry"),
    ("Không có file nào còn thiếu.", "No missing files."),
    ("Đã xoá", "Deleted"),
    ("Đã khôi phục", "Restored"),
    ("Không xoá hết được", "Could not fully delete"),
    ("đã đăng ký đổi tên lúc khởi động", "rename registered for next boot"),
    ("Không tạo được tác vụ gắn junction", "Could not create the junction task"),
    ("Đã xác nhận trong registry + tạo tác vụ. Hãy RESTART máy (không phải Shut down).", "Confirmed in registry + task created. RESTART the PC (not Shut down)."),
    ("Không thấy mục đăng ký trong registry — kết quả chưa chắc chắn.", "Registry entry not found — result is uncertain."),
    ("Không chép được (đang bị khoá):", "Cannot copy (locked):"),
    ("Không đổi tên được thư mục khôi phục", "Cannot rename the restored folder"),
    ("Không đổi tên được", "Cannot rename"),
    ("Có tiến trình (explorer, G HUB, app dùng GPU…) đang giữ file bên trong; hãy dùng nút \"Hoàn tất khi khởi động lại\" để hệ thống tự đổi tên lúc boot.", "A process (explorer, G HUB, a GPU app…) is holding files inside; use the \"Finish on restart\" button so Windows renames it at boot."),
    ("Không tạo được junction", "Cannot create junction"),
    ("Junction tạo xong nhưng không truy cập được, đã hoàn tác", "Junction was created but is not accessible; rolled back"),
    ("Quá nhiều bản cũ — hãy xoá bớt .cm_old*", "Too many old copies — delete some .cm_old*"),
    ("Không đăng ký được đổi tên khi khởi động", "Cannot register boot-time rename"),
    ("Không dọn được", "Cannot clean up"),
    ("Cần quyền Administrator", "Administrator rights required"),
    ("Không phải thư mục thật", "Not a real folder"),
    ("Đã huỷ.", "Cancelled."),
    ("Đã huỷ", "Cancelled"),
];

/// Dịch chuỗi do core sinh ra sang EN (VI: giữ nguyên).
pub fn core_text(lang: Lang, s: &str) -> String {
    if lang.vi() {
        return s.to_string();
    }
    let mut out = s.to_string();
    for (vi, en) in CORE {
        if out.contains(vi) {
            out = out.replace(vi, en);
        }
    }
    out
}
