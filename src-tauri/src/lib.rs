mod file_safety;
mod render;

use serde::Serialize;

/// 预览返回值。
///
/// 只回 `pages` 里请求的那一段 SVG，不是全部 —— 实测 17 页文档的 SVG 总量 4.6MB，
/// 每次按键都把它整个塞过 IPC 再让 WebView 解析 DOM，编译只花 88ms，卡的是这一步。
/// 所以按窗口取页，`total` 让前端知道该占多高的滚动条。
#[derive(Serialize)]
pub struct Preview {
    pub total: usize,
    pub first: usize,
    pub pages: Vec<String>,
    pub compile_ms: u64,
}

#[tauri::command]
fn render_preview(markdown: String, first: usize, count: usize) -> Result<Preview, String> {
    let t = std::time::Instant::now();
    let all = render::render_svg_pages(&markdown)?;
    let compile_ms = t.elapsed().as_millis() as u64;

    let total = all.len();
    let first = first.min(total.saturating_sub(1));
    let pages = all.into_iter().skip(first).take(count.max(1)).collect();
    Ok(Preview { total, first, pages, compile_ms })
}

#[tauri::command]
fn export_pdf(markdown: String, path: String) -> Result<u64, String> {
    // 导出与预览走同一条编译路径 —— 这就是「所见即所得」的实现，不是靠对齐两个引擎。
    let pdf = render::render_pdf(&markdown)?;
    let len = pdf.len() as u64;
    std::fs::write(&path, pdf).map_err(|e| format!("写入失败: {e}"))?;
    Ok(len)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![render_preview, export_pdf])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

// 给 examples/ 里的基准测试用
pub use render::{render_pdf, render_svg_pages};
