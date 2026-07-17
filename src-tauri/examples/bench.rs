// 实测：改一个字 → 重编 → 出 SVG 的端到端延迟（不含 IPC/WebView 绘制）
fn main() {
    let md = std::fs::read_to_string("/tmp/mtbench/big.md").expect("读大文档失败");
    println!("文档大小: {} 字符", md.len());

    // 冷启动（含字体解析）
    let t = std::time::Instant::now();
    let pages = marktype_lib::render_svg_pages(&md, &marktype_lib::theme_by_id("academic")).expect("首次渲染失败");
    println!("冷启动首次渲染: {:?}  → {} 页", t.elapsed(), pages.len());

    // 模拟「改一个字」：每次在末尾追加一个字符后重编
    let mut times = vec![];
    for i in 0..5 {
        let edited = format!("{md}\n\n改动第 {i} 次。");
        let t = std::time::Instant::now();
        let p = marktype_lib::render_svg_pages(&edited, &marktype_lib::theme_by_id("academic")).expect("增量渲染失败");
        let d = t.elapsed();
        times.push(d);
        println!("  改一个字 #{i}: {:?}  ({} 页, 总 SVG {} KB)",
                 d, p.len(), p.iter().map(|s| s.len()).sum::<usize>() / 1024);
    }
    let avg = times.iter().sum::<std::time::Duration>() / times.len() as u32;
    println!("增量重编平均: {:?}", avg);
}
