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
// ⚠️ 用 r##"…"## 而不是 r#"…"#：模板里有 rgb("#d0d7de") 这种十六进制色值，
// 其中的 `"#` 会直接把 r#" 原始字符串闭合掉，报一堆莫名其妙的语法错。
const TEMPLATE: &str = r##"
#import "@preview/cmarker:0.1.6"
#import "@preview/mitex:0.2.7": mitex

// 主题是**数据**：从 sys.inputs 拿一份配置，所有样式由它驱动。
// 模板里不该出现任何 `if theme == "academic"` 之类的分支 —— 新增能力就加配置字段。
// 与 markdown 走同一条 sys.inputs 通道，注入边界一致（不拼字符串）。
#let cfg = json(bytes(sys.inputs.theme))

#let body-fonts = if cfg.emoji { cfg.body.font } else {
  cfg.body.font.filter(f => f != "Noto Color Emoji")
}

#set page(
  paper: cfg.page.paper,
  margin: (
    top: cfg.page.margin_top * 1cm,
    bottom: cfg.page.margin_bottom * 1cm,
    x: cfg.page.margin_x * 1cm,
  ),
)
#set text(font: body-fonts, size: cfg.body.size_pt * 1pt, fill: rgb(cfg.body.color), lang: "zh")
#set par(justify: cfg.body.justify, leading: cfg.body.leading_em * 1em)

#show heading: it => {
  let lvl = it.level
  let scale = cfg.heading.size_scale - (lvl - 1) * cfg.heading.scale_step
  let scale = calc.max(scale, 1.0)
  block(
    above: cfg.heading.space_above_em * 1em,
    below: cfg.heading.space_below_em * 1em,
  )[
    #set text(
      font: cfg.heading.font,
      size: cfg.body.size_pt * scale * 1pt,
      weight: cfg.heading.weight,
      fill: rgb(cfg.heading.color),
    )
    #it.body
    #if lvl == 1 and cfg.heading.rule_under_h1 {
      v(0.3em)
      line(length: 100%, stroke: 0.5pt + rgb(cfg.heading.color))
    }
  ]
}

#show raw: set text(font: cfg.code.font, size: cfg.code.size_pt * 1pt)
#show raw.where(block: true): it => {
  if cfg.code.background == "" { it } else {
    block(
      width: 100%,
      fill: rgb(cfg.code.background),
      radius: cfg.code.radius_pt * 1pt,
      inset: 0.7em,
      it,
    )
  }
}

// 表格风格三选一，同样由配置决定
#let table-stroke = if cfg.table == "Grid" {
  0.5pt + rgb("#d0d7de")
} else if cfg.table == "Booktabs" {
  (x, y) => (
    top: if y == 0 { 1.2pt } else if y == 1 { 0.6pt } else { 0pt },
    bottom: 0pt,
  )
} else {
  (x, y) => (top: if y == 1 { 0.6pt } else { 0pt }, bottom: 0pt)
}
#set table(stroke: table-stroke, inset: 0.5em)
#show table: set text(size: (cfg.body.size_pt - 1) * 1pt)

#cmarker.render(sys.inputs.md, math: mitex)
"##;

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

/// **唯一**的编译入口：预览 SVG 与导出 PDF 都走这里，主题配置在这里应用一次。
/// 单引擎的意义就在这 —— 配置不会「预览应用一遍、导出再应用一遍」而对不上。
fn compile(markdown: &str, theme: &crate::theme::Theme) -> Result<PagedDocument, String> {
    let theme_json = serde_json::to_string(theme).map_err(|e| e.to_string())?;
    let mut inputs = Dict::new();
    inputs.insert("md".into(), markdown.into_value());
    inputs.insert("theme".into(), theme_json.into_value());

    engine()
        .compile_with_input(inputs)
        .output
        .map_err(|e| format!("{e:?}"))
}

/// 预览：每页一份 SVG 字符串。
pub fn render_svg_pages(markdown: &str, theme: &crate::theme::Theme) -> Result<Vec<String>, String> {
    let doc = compile(markdown, theme)?;
    let opts = typst_svg::SvgOptions::default();
    Ok(doc.pages().iter().map(|p| typst_svg::svg(p, &opts)).collect())
}

/// 导出：PDF 字节。与预览同一条编译路径，所以所见即所得。
pub fn render_pdf(markdown: &str, theme: &crate::theme::Theme) -> Result<Vec<u8>, String> {
    let doc = compile(markdown, theme)?;
    typst_pdf::pdf(&doc, &Default::default()).map_err(|e| format!("{e:?}"))
}
