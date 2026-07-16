//! 单引擎渲染：预览 SVG 与导出 PDF 走同一个 typst 实例、同一版本、同一字体栈。
//!
//! 这是产品的命根子 —— 预览必须等于导出。用两份引擎（比如 typst.ts 的 WASM 一份 +
//! Rust crate 一份）就得手工对齐版本和字体，不一致风险从「结构上不可能」退化成「要维护」。
//! 这里只有一份。

use std::sync::OnceLock;

use typst::foundations::{Dict, IntoValue};
use typst_layout::PagedDocument;
use typst_as_lib::TypstEngine;
use typst_as_lib::cached_file_resolver::IntoCachedFileResolver;
use typst_as_lib::file_resolver::FileSystemResolver;

/// 包裹用户 markdown 的 Typst 模板。
///
/// markdown 经 `sys.inputs` 传入，不是拼进源码 —— 拼字符串就要处理引号/反斜杠转义，
/// 用户随便写个 `\` 或 `"` 就能把编译搞炸。
///
/// mitex 锁 0.2.7：0.2.5 在 typst 0.15 上直接编译失败（unknown variable: kai，
/// 错在 mitex 自己的 spec 里）。cmarker 默认**不处理数学**（渲成字面量 $E=mc^2$），
/// 靠 mitex 补。两个包都从本地 vendor 目录解析，不联网。
const TEMPLATE: &str = r#"
#import "@preview/cmarker:0.1.6"
#import "@preview/mitex:0.2.7": mitex

#set page(paper: "a4", margin: (top: 2.5cm, bottom: 2.5cm, left: 2.8cm, right: 2.8cm))
#set text(
  font: ("New Computer Modern", "Noto Serif SC", "Noto Color Emoji"),
  lang: "zh",
  size: 11pt,
)
#set par(justify: true, leading: 0.8em)

#cmarker.render(sys.inputs.md, math: mitex)
"#;

/// 字体只加载一次。三份缺一不可：
/// - Noto Serif SC **Regular（静态字重）** —— 中文正文。typst crate **不会自动扫系统字体**
///   （CLI 才会），不喂就没中文。**必须用静态字重文件，不能用变量字体**：NotoSerifSC[wght].ttf
///   的 wght 轴 default=200，而 Typst 不做变量轴实例化、只认默认实例，于是整篇正文都是
///   ExtraLight。在模板里写 `weight: 400` **无效** —— 实测 PDF 字节数一字未变，仍是 ExtraLight。
/// - Noto Color Emoji —— 彩色 emoji。10.6MB，比 Apple Color Emoji 的 192MB 小一个量级。
/// - typst-assets —— 含 New Computer Modern Math。**不喂数学字体，所有公式都是豆腐块 □=□□²**。
fn fonts() -> &'static Vec<Vec<u8>> {
    static FONTS: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts: Vec<Vec<u8>> = typst_assets::fonts().map(|f| f.to_vec()).collect();
        fonts.push(include_bytes!("../vendor/fonts/NotoSerifSC-Regular.otf").to_vec());
        fonts.push(include_bytes!("../vendor/fonts/NotoSerifSC-Bold.otf").to_vec());
        fonts.push(include_bytes!("../vendor/fonts/NotoColorEmoji.ttf").to_vec());
        fonts
    })
}

fn vendor_packages_root() -> std::path::PathBuf {
    // 打包后资源在 bundle 里；开发时用源码树。真正接 Tauri 资源目录留到 M2。
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("vendor/packages")
}

fn engine() -> TypstEngine<typst_as_lib::TypstTemplateMainFile> {
    TypstEngine::builder()
        .main_file(TEMPLATE)
        .fonts(fonts().clone())
        // 本地 vendor 解析 @preview 包，不联网
        // local_package_root 才是 @preview 包的解析根；只传 new(root) 的话它会回退到
        // ~/Library/Application Support/typst/packages 并去联网下载。
        .add_file_resolver(
            FileSystemResolver::new(vendor_packages_root())
                .local_package_root(vendor_packages_root())
                .into_cached(),
        )
        .build()
}

fn compile(markdown: &str) -> Result<PagedDocument, String> {
    let mut inputs = Dict::new();
    inputs.insert("md".into(), markdown.into_value());

    engine()
        .compile_with_input(inputs)
        .output
        .map_err(|e| format!("{e:?}"))
}

/// 预览：每页一份 SVG 字符串。
pub fn render_svg_pages(markdown: &str) -> Result<Vec<String>, String> {
    let doc = compile(markdown)?;
    let opts = typst_svg::SvgOptions::default();
    Ok(doc.pages().iter().map(|p| typst_svg::svg(p, &opts)).collect())
}

/// 导出：PDF 字节。与预览同一条编译路径，所以所见即所得。
pub fn render_pdf(markdown: &str) -> Result<Vec<u8>, String> {
    let doc = compile(markdown)?;
    typst_pdf::pdf(&doc, &Default::default()).map_err(|e| format!("{e:?}"))
}
