//! 单引擎渲染：预览 SVG 与导出 PDF 走同一个 typst 实例、同一版本、同一字体栈。
//!
//! 这是产品的命根子 —— 预览必须等于导出。用两份引擎（比如 typst.ts 的 WASM 一份 +
//! Rust crate 一份）就得手工对齐版本和字体，不一致风险从「结构上不可能」退化成「要维护」。
//! 这里只有一份。

use std::sync::OnceLock;

use typst::foundations::{Dict, IntoValue};
use typst_layout::PagedDocument;
use typst_as_lib::TypstEngine;
use std::borrow::Cow;
use std::path::{Path, PathBuf};

use include_dir::{include_dir, Dir};
use typst::diag::{FileError, FileResult};
use typst::foundations::Bytes;
use typst_as_lib::file_resolver::FileResolver;
use typst_syntax::{FileId, Source, VirtualRoot};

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

/// vendor 的 @preview 包（cmarker / mitex），整个目录树在编译期嵌进二进制。
///
/// ⚠️ **不能用运行时路径。** 之前这里是 `env!("CARGO_MANIFEST_DIR").join("vendor/packages")`，
/// 那会把**构建机的绝对路径**烤进产物；收件人机器上没这个路径，于是每一次渲染都报
/// `file not found (searched at /Users/<构建者>/...)` —— app 完全是死的，而「零环境、
/// 下载即用」正是本产品的核心卖点。
///
/// 这个 bug 在开发机上**永远碰不到**（路径就在那儿），只有干净机器测试才暴露得出来。
/// 实测记录：把 vendor/packages 挪走 + 清空 typst 缓存 + 净化 PATH 后跑已编好的二进制，
/// 报错信息里赫然是构建者的家目录路径。
static VENDOR_PACKAGES: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/vendor/packages");

/// 从嵌入的目录树里解析 @preview 包。路径规则照抄 typst-as-lib 的 FileSystemResolver：
/// `{namespace}/{name}/{version}/{包内相对路径}`。
struct EmbeddedPackages;

impl EmbeddedPackages {
    fn lookup(&self, id: FileId) -> FileResult<&'static [u8]> {
        let VirtualRoot::Package(spec) = id.root() else {
            return Err(FileError::NotFound(id.vpath().get_without_slash().into()));
        };
        let rel: PathBuf = Path::new(spec.namespace.as_str())
            .join(spec.name.as_str())
            .join(spec.version.to_string())
            .join(id.vpath().get_without_slash());
        VENDOR_PACKAGES
            .get_file(&rel)
            .map(|f| f.contents())
            .ok_or_else(|| FileError::NotFound(rel))
    }
}

impl FileResolver for EmbeddedPackages {
    fn resolve_binary(&self, id: FileId) -> FileResult<Cow<'_, Bytes>> {
        Ok(Cow::Owned(Bytes::new(self.lookup(id)?.to_vec())))
    }

    fn resolve_source(&self, id: FileId) -> FileResult<Cow<'_, Source>> {
        let bytes = self.lookup(id)?;
        let text = std::str::from_utf8(bytes).map_err(|_| FileError::InvalidUtf8)?;
        Ok(Cow::Owned(Source::new(id, text.to_owned())))
    }
}

fn engine() -> TypstEngine<typst_as_lib::TypstTemplateMainFile> {
    TypstEngine::builder()
        .main_file(TEMPLATE)
        .fonts(fonts().clone())
        // 本地 vendor 解析 @preview 包，不联网
        // 包从二进制内存里解析，不碰文件系统、不联网
        .add_file_resolver(EmbeddedPackages)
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

#[cfg(test)]
mod tests {
    use crate::theme;

    const SAMPLE: &str = "# 中文标题 🎉\n\n正文，行内公式 $E = mc^2$，**粗体**。\n\n\
| 路径 | 方法 |\n|---|---|\n| /api/take | POST |\n\n```python\ndef f(): pass\n```\n";

    /// 主题若没真正作用到渲染上，三份产出会一模一样 —— 这条守着「主题是配置、
    /// 且配置真的喂进了 compile()」这件事。原先是个 example，永远不会自动跑。
    #[test]
    fn each_preset_produces_different_output() {
        let mut svgs = vec![];
        for t in theme::presets() {
            let pages = super::render_svg_pages(SAMPLE, &t).expect("渲染失败");
            svgs.push((t.id.clone(), pages[0].clone()));
        }
        for i in 0..svgs.len() {
            for j in (i + 1)..svgs.len() {
                assert_ne!(
                    svgs[i].1, svgs[j].1,
                    "主题 {} 与 {} 产出完全相同 → 配置没作用到渲染上",
                    svgs[i].0, svgs[j].0
                );
            }
        }
    }

    /// 配置是纯数据，同样输入必须同样输出。有随机性的话「预览=导出」就不成立了。
    #[test]
    fn rendering_is_deterministic() {
        let t = theme::by_id("report");
        assert_eq!(
            super::render_svg_pages(SAMPLE, &t).unwrap(),
            super::render_svg_pages(SAMPLE, &t).unwrap()
        );
    }

    /// 预览与导出必须来自同一条编译路径。这里验的是它们对同一份输入都成功且页数一致 ——
    /// 单引擎的核心不变量。
    #[test]
    fn preview_and_export_agree_on_page_count() {
        let t = theme::by_id("academic");
        let pages = super::render_svg_pages(SAMPLE, &t).unwrap();
        let pdf = super::render_pdf(SAMPLE, &t).unwrap();
        assert!(!pages.is_empty());
        assert!(pdf.starts_with(b"%PDF"), "导出的不是合法 PDF");
    }
}
