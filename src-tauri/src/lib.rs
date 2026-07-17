mod theme;
mod doc_state;
mod file_safety;
mod render;

use std::path::PathBuf;
use std::sync::Mutex;

use doc_state::Document;
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{Emitter, Manager, RunEvent, WindowEvent};


#[derive(Default)]
struct DocStore(Mutex<Document>);

/// 预览返回值。只回请求窗口内的页，不是全部 —— 实测 17 页文档 SVG 总量 4.6MB，
/// 编译只花 88ms，卡的是把它整个塞过 IPC 再让 WebView 解析 DOM。
#[derive(Serialize)]
struct Preview {
    total: usize,
    first: usize,
    pages: Vec<String>,
    compile_ms: u64,
}

#[derive(Serialize, Clone)]
struct DocStatus {
    path: Option<String>,
    file_name: Option<String>,
    /// 有文件且相对磁盘有改动 → ⌘S / badge
    has_unsaved_file_changes: bool,
    /// 任意情况下退出会丢东西（含没落盘的内存内容）→ 退出/清空确认
    has_discardable_content: bool,
    externally_modified: bool,
}

fn status_of(doc: &Document) -> DocStatus {
    let externally_modified = match (&doc.path, doc.known_mtime) {
        (Some(p), Some(t)) => file_safety::is_externally_modified(p, t),
        _ => false,
    };
    DocStatus {
        path: doc.path.as_ref().map(|p| p.display().to_string()),
        file_name: doc
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|s| s.to_string_lossy().into_owned()),
        has_unsaved_file_changes: doc.has_unsaved_file_changes(),
        has_discardable_content: doc.has_discardable_content(),
        externally_modified,
    }
}

/// 列出内置主题。主题是数据，前端只是把它渲染成一个下拉框 ——
/// 将来「逐项自定义」也只是把这份数据做成可编辑表单，渲染路径不用动。
#[tauri::command]
fn list_themes() -> Vec<theme::Theme> {
    theme::presets()
}

#[tauri::command]
fn render_preview(
    markdown: String,
    theme_id: String,
    first: usize,
    count: usize,
) -> Result<Preview, String> {
    let t = std::time::Instant::now();
    let all = render::render_svg_pages(&markdown, &theme::by_id(&theme_id))?;
    let compile_ms = t.elapsed().as_millis() as u64;
    let total = all.len();
    let first = first.min(total.saturating_sub(1));
    let pages = all.into_iter().skip(first).take(count.max(1)).collect();
    Ok(Preview { total, first, pages, compile_ms })
}

/// 前端每次改动都推过来 —— 退出拦截在 Rust 侧同步判断，必须拿得到当前正文。
#[tauri::command]
fn update_content(store: tauri::State<'_, DocStore>, content: String) -> DocStatus {
    let mut doc = store.0.lock().unwrap();
    doc.content = content;
    status_of(&doc)
}

#[tauri::command]
fn open_file(store: tauri::State<'_, DocStore>, path: String) -> Result<(String, DocStatus), String> {
    let path = PathBuf::from(path);
    let content = std::fs::read_to_string(&path).map_err(|e| format!("打开失败: {e}"))?;
    let mtime = std::fs::metadata(&path).ok().and_then(|m| m.modified().ok());

    let mut doc = store.0.lock().unwrap();
    doc.path = Some(path);
    doc.saved_content = content.clone();
    doc.content = content.clone();
    doc.known_mtime = mtime;
    Ok((content, status_of(&doc)))
}

/// `force` = 用户已在「文件已被其他程序修改」的对话框里明确选了覆盖。
#[tauri::command]
fn save_file(
    store: tauri::State<'_, DocStore>,
    path: Option<String>,
    force: bool,
) -> Result<DocStatus, String> {
    let mut doc = store.0.lock().unwrap();
    let target = match path.map(PathBuf::from).or_else(|| doc.path.clone()) {
        Some(p) => p,
        None => return Err("没有目标路径".into()),
    };
    let content = doc.content.clone();
    let known = doc.known_mtime;

    match file_safety::save(&target, &content, known, force) {
        Ok(mtime) => {
            doc.path = Some(target);
            doc.mark_saved(mtime);
            Ok(status_of(&doc))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// 前端确认「仍要退出」后调这里。清掉脏状态再退，避免又触发一轮拦截。
#[tauri::command]
fn force_quit(app: tauri::AppHandle, store: tauri::State<'_, DocStore>) {
    store.0.lock().unwrap().content.clear();
    app.exit(0);
}

#[tauri::command]
fn export_pdf(markdown: String, theme_id: String, path: String) -> Result<u64, String> {
    // 与预览同一条编译路径、同一份主题配置 —— 「所见即所得」是结构上同源，
    // 不是靠「预览应用一遍样式、导出再应用一遍」去对齐。
    let pdf = render::render_pdf(&markdown, &theme::by_id(&theme_id))?;
    let len = pdf.len() as u64;
    std::fs::write(&path, pdf).map_err(|e| format!("写入失败: {e}"))?;
    Ok(len)
}

/// 自建菜单，只为一件事：**把 ⌘Q 抢过来**。
///
/// Tauri 在 macOS 上默认装的菜单里，Quit 是 `PredefinedMenuItem::quit()` —— 它直接走
/// NSApplication terminate，**既不触发 CloseRequested 也不触发 ExitRequested**（实测：
/// 两个 handler 里打日志，⌘Q 后一行都没有，进程直接没了）。所以「拦 ExitRequested」
/// 对 ⌘Q 从一开始就是无效的，必须换成自定义 MenuItem 走 on_menu_event。
///
/// 代价：一旦自建菜单，**默认的编辑菜单就没了**，webview 里的 ⌘C/⌘V/⌘Z 会全部失效。
/// 所以下面必须把 undo/redo/cut/copy/paste/select_all 手工补回来。
fn build_menu<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> tauri::Result<Menu<R>> {
    let quit = MenuItem::with_id(app, "quit", "退出 Marktype", true, Some("cmd+q"))?;
    let app_menu = Submenu::with_items(
        app,
        "Marktype",
        true,
        &[
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;
    // 必补：不然 CodeMirror 里连复制粘贴都用不了
    let edit_menu = Submenu::with_items(
        app,
        "编辑",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&app_menu, &edit_menu])
}

/// ⌘Q / 菜单退出的统一入口。有可丢内容就拦下并让前端弹确认，否则直接退。
fn request_quit<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if has_discardable(app) {
        let _ = app.emit("confirm-discard", ());
    } else {
        app.exit(0);
    }
}

fn has_discardable<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    let store = app.state::<DocStore>();
    let doc = store.0.lock().unwrap();
    doc.has_discardable_content()
}

/// 退出拦截。
///
/// 两条**独立**路径，缺一条就还是会丢数据：
/// - `WindowEvent::CloseRequested` —— 关窗（红叉 / ⌘W）
/// - `RunEvent::ExitRequested` —— **⌘Q 走这条，不走上面那条**；OS 关机/登出也尽力走这里
///
/// 都挂 `has_discardable_content` 而**不是** `has_unsaved_file_changes` —— 后者对
/// 「还没存成文件的内存内容」恒为 false，挂错就等于把前身那个静默丢数据的 bug 搬过来。
///
/// ⚠️ **确认框必须由前端弹，不能在这两个回调里弹原生对话框。**
/// 实测踩过两次：
/// 1. 回调里直接 `dialog().show(..)` → 对话框**根本不显示**，回调却立刻以 confirmed=true
///    触发 → 「拦截」变成「静默丢弃」，比不拦更糟。
/// 2. 改成开线程 + `blocking_show()` → 对话框仍然不显示，进程被拦住但用户看不到任何东西，
///    ⌘Q 像是坏了。原因：rfd 要在主线程 present NSAlert，从后台线程调会派发回主线程等待，
///    而主线程此刻正卡在退出流程里。
///
/// 所以这里只做「拦下 + 发事件」，webview 是活的，由它弹确认，用户点了再调 force_quit。
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .menu(build_menu)
        .on_menu_event(|app, event| {
            if event.id() == "quit" {
                request_quit(app);
            }
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(DocStore::default())
        .invoke_handler(tauri::generate_handler![
            render_preview,
            list_themes,
            update_content,
            open_file,
            save_file,
            export_pdf,
            force_quit
        ])
        // 路径一：关窗（红叉 / ⌘W）
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle().clone();
                if has_discardable(&app) {
                    api.prevent_close();
                    // 交给前端弹确认，别在这里弹原生框 —— 见 run() 里的说明
                    let _ = app.emit("confirm-discard", ());
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    // 路径二：⌘Q / 最后一个窗口关闭 / OS 关机登出（尽力而为）。
    // ⌘Q **不走** CloseRequested，只有这里能拦 —— 少一条就还是会丢数据。
    app.run(|app_handle, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            if has_discardable(app_handle) {
                api.prevent_exit();
                let _ = app_handle.emit("confirm-discard", ());
            }
        }
    });
}

pub use render::{render_pdf, render_svg_pages};
pub use theme::by_id as theme_by_id;
