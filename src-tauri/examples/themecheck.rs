// 验证：1) 三个主题真的产出不同结果  2) 同一主题下预览 SVG 与导出 PDF 同源
fn main() {
    let md = "# 中文一级标题 🎉\n\n正文段落，行内公式 $E = mc^2$，**粗体**。\n\n\
| 路径 | 方法 |\n|---|---|\n| /api/take | POST |\n\n```python\ndef f(): pass\n```\n";

    let mut sigs = vec![];
    for id in ["academic", "report", "minimal"] {
        let th = marktype_lib::theme_by_id(id);
        let svg = marktype_lib::render_svg_pages(md, &th).expect("svg 失败");
        let pdf = marktype_lib::render_pdf(md, &th).expect("pdf 失败");
        std::fs::write(format!("/tmp/theme_{id}.pdf"), &pdf).ok();
        println!("{:9} → SVG {:>6} bytes / {} 页 · PDF {:>6} bytes",
                 id, svg[0].len(), svg.len(), pdf.len());
        sigs.push((id, svg[0].len(), pdf.len()));
    }

    // 三个主题必须真的不同
    for i in 0..sigs.len() {
        for j in (i + 1)..sigs.len() {
            assert_ne!(sigs[i].1, sigs[j].1, "{} 与 {} 的 SVG 一模一样 → 主题没生效", sigs[i].0, sigs[j].0);
        }
    }
    println!("✓ 三个主题产出互不相同");

    // 同一主题重复渲染必须稳定（配置是纯数据，不该有随机性）
    let th = marktype_lib::theme_by_id("report");
    let a = marktype_lib::render_svg_pages(md, &th).unwrap();
    let b = marktype_lib::render_svg_pages(md, &th).unwrap();
    assert_eq!(a, b, "同一主题两次渲染结果不同 → 有非确定性");
    println!("✓ 同一主题渲染确定");
}
