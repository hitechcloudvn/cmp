//! Vỏ ứng dụng: giao diện nằm sẵn trong máy, dữ liệu lấy từ hệ thống người dùng chọn.
//! Trang web bên ngoài không bao giờ được nạp vào cửa sổ này, nên không chạm tới các lệnh dưới đây.
use base64::Engine;
use std::io::Write;
use tauri::{AppHandle, Runtime, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_fs::{FsExt, OpenOptions};
use tauri_plugin_notification::{NotificationExt, PermissionState};

/// Hỏi nơi lưu rồi ghi tệp. Trả `false` khi người dùng bấm huỷ.
#[tauri::command]
async fn save_file<R: Runtime>(app: AppHandle<R>, name: String, data: String) -> Result<bool, String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| e.to_string())?;
    let name: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '\0')).collect();
    let Some(path) = app.dialog().file().set_file_name(name).blocking_save_file() else { return Ok(false) };
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(true);
    app.fs().open(path, o).and_then(|mut f| f.write_all(&bytes)).map_err(|e| e.to_string())?;
    Ok(true)
}
#[tauri::command]
async fn notify<R: Runtime>(app: AppHandle<R>, title: String, body: String) -> Result<(), String> {
    let n = app.notification();
    if n.permission_state().map_err(|e| e.to_string())? != PermissionState::Granted && n.request_permission().map_err(|e| e.to_string())? != PermissionState::Granted { return Ok(()); }
    n.builder().title(title).body(body).show().map_err(|e| e.to_string())
}
#[tauri::command]
fn print_page<R: Runtime>(window: tauri::WebviewWindow<R>) -> Result<(), String> {
    #[cfg(desktop)]
    return window.print().map_err(|e| e.to_string());
    #[cfg(mobile)]
    { let _ = window; Err("không in được trên máy này".into()) }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let b = tauri::Builder::default();
    #[cfg(desktop)]
    let b = b.plugin(tauri_plugin_single_instance::init(|app, _, _| {
        use tauri::Manager;
        if let Some(w) = app.get_webview_window("main") { let _ = w.unminimize(); let _ = w.set_focus(); }
    })).plugin(tauri_plugin_window_state::Builder::default().build());
    #[cfg(mobile)]
    let b = b.plugin(tauri_plugin_biometric::init()).plugin(tauri_plugin_barcode_scanner::init());
    b.plugin(tauri_plugin_opener::init()).plugin(tauri_plugin_notification::init()).plugin(tauri_plugin_dialog::init()).plugin(tauri_plugin_fs::init())
        .invoke_handler(tauri::generate_handler![save_file, notify, print_page])
        .setup(|app| {
            let w = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                // Chỉ cho phép trang nằm trong ứng dụng.
                .on_navigation(|u| matches!(u.scheme(), "tauri" | "about" | "blob") || u.host_str() == Some("tauri.localhost"));
            #[cfg(desktop)]
            let w = w.title("HiTechCloud").inner_size(1280.0, 820.0).min_inner_size(380.0, 560.0);
            w.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("không mở được ứng dụng");
}
