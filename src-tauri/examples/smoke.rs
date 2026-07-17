// 验证单引擎链路：md → cmarker+mitex(本地 vendor) → typst → SVG + PDF
fn main() {
    let md = "# 中文标题 🎉\n\n正文与彩色 emoji 🚀，行内公式 $E = mc^2$，**粗体**与~~删除线~~。\n\n\
| 路径 | 方法 |\n|---|---|\n| /api/im/conversation/take | POST |\n\n\
```python\ndef hello(): print(\"你好\")\n```\n";

    let t0 = std::time::Instant::now();
    match marktype_lib::render_svg_pages(md, &marktype_lib::theme_by_id("academic")) {
        Ok(pages) => {
            println!("✓ SVG {} 页，首页 {} bytes，耗时 {:?}", pages.len(), pages[0].len(), t0.elapsed());
            std::fs::write("/tmp/mt_page1.svg", &pages[0]).ok();
        }
        Err(e) => { eprintln!("✗ SVG 失败: {e}"); std::process::exit(1); }
    }
    let t1 = std::time::Instant::now();
    match marktype_lib::render_pdf(md, &marktype_lib::theme_by_id("academic")) {
        Ok(pdf) => {
            println!("✓ PDF {} bytes，耗时 {:?}", pdf.len(), t1.elapsed());
            std::fs::write("/tmp/mt_out.pdf", &pdf).ok();
        }
        Err(e) => { eprintln!("✗ PDF 失败: {e}"); std::process::exit(1); }
    }
}
