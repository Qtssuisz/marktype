fn main() {
    let md = std::fs::read_to_string("/tmp/bold_test.md").unwrap();
    let pdf = marktype_lib::render_pdf(&md, &marktype_lib::theme_by_id("academic")).expect("失败");
    std::fs::write("/tmp/bold.pdf", &pdf).unwrap();
    println!("ok {} bytes", pdf.len());
}
