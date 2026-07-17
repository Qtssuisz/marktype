//! 主题 = 一套样式配置的不同取值，**不是三份硬编码模板**。
//!
//! 这是个架构决定，不是实现细节：路线图里「用户可视化逐项自定义所有元素」本质就是给
//! 下面这个 `Theme` 结构套一个 UI。做成三份模板的话，那一步就得推倒重来；做成数据，
//! 那一步只是加前端 —— 渲染路径一行都不用动。
//!
//! 所以新增样式能力时，**加字段、不加分支**。任何 `if theme_id == "academic"` 都是错的。

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PageStyle {
    /// Typst 纸张名，如 "a4"
    pub paper: String,
    /// 页边距（cm）
    pub margin_top: f64,
    pub margin_bottom: f64,
    pub margin_x: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct BodyStyle {
    /// 字体回退链。第一个命中的生效，所以中文字体要排在西文之后、emoji 之前。
    pub font: Vec<String>,
    pub size_pt: f64,
    /// 行距（em）。Typst 的 leading 是行间空隙，不是行高。
    pub leading_em: f64,
    pub justify: bool,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct HeadingStyle {
    pub font: Vec<String>,
    /// 一级标题字号相对正文的倍数；下级按 `scale_step` 递减。
    pub size_scale: f64,
    pub scale_step: f64,
    /// Typst 字重：100..900
    pub weight: u16,
    pub color: String,
    pub space_above_em: f64,
    pub space_below_em: f64,
    /// 一级标题下方是否压一条横线
    pub rule_under_h1: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct CodeStyle {
    pub font: Vec<String>,
    pub size_pt: f64,
    /// 代码块底色。留空则不铺底。
    pub background: String,
    pub radius_pt: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum TableStyle {
    /// booktabs 风格：只有横线，上下加粗，无竖线
    Booktabs,
    /// 完整网格
    Grid,
    /// 仅表头下一条线
    Minimal,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub page: PageStyle,
    pub body: BodyStyle,
    pub heading: HeadingStyle,
    pub code: CodeStyle,
    pub table: TableStyle,
    /// 关掉后 emoji 走正文字体（多半渲染成豆腐块）。给「正式文档不要 emoji」的场景。
    pub emoji: bool,
}

/// 内置字体的家族名。改这里要同步 render.rs 里 include_bytes! 的那几个文件。
const CJK_SERIF: &str = "Noto Serif CJK SC";
const LATIN_SERIF: &str = "New Computer Modern";
const MONO: &str = "DejaVu Sans Mono";
const EMOJI: &str = "Noto Color Emoji";

fn body_fonts() -> Vec<String> {
    vec![LATIN_SERIF.into(), CJK_SERIF.into(), EMOJI.into()]
}

pub fn presets() -> Vec<Theme> {
    vec![
        // 学术：紧凑、克制、正文两端对齐，标题不抢戏
        Theme {
            id: "academic".into(),
            name: "学术".into(),
            page: PageStyle { paper: "a4".into(), margin_top: 2.5, margin_bottom: 2.5, margin_x: 2.8 },
            body: BodyStyle {
                font: body_fonts(),
                size_pt: 10.5,
                leading_em: 0.75,
                justify: true,
                color: "#1a1a1a".into(),
            },
            heading: HeadingStyle {
                font: body_fonts(),
                size_scale: 1.45,
                scale_step: 0.15,
                weight: 700,
                color: "#1a1a1a".into(),
                space_above_em: 1.4,
                space_below_em: 0.6,
                rule_under_h1: true,
            },
            code: CodeStyle {
                font: vec![MONO.into(), CJK_SERIF.into()],
                size_pt: 9.0,
                background: "#f6f8fa".into(),
                radius_pt: 3.0,
            },
            table: TableStyle::Booktabs,
            emoji: true,
        },
        // 报告：宽松、标题带色、留白多，适合发给别人看
        Theme {
            id: "report".into(),
            name: "报告".into(),
            page: PageStyle { paper: "a4".into(), margin_top: 2.2, margin_bottom: 2.2, margin_x: 2.2 },
            body: BodyStyle {
                font: body_fonts(),
                size_pt: 11.0,
                leading_em: 0.95,
                justify: true,
                color: "#24292f".into(),
            },
            heading: HeadingStyle {
                font: body_fonts(),
                size_scale: 1.7,
                scale_step: 0.2,
                weight: 700,
                color: "#0b4f8a".into(),
                space_above_em: 1.8,
                space_below_em: 0.8,
                rule_under_h1: true,
            },
            code: CodeStyle {
                font: vec![MONO.into(), CJK_SERIF.into()],
                size_pt: 9.5,
                background: "#f6f8fa".into(),
                radius_pt: 5.0,
            },
            table: TableStyle::Grid,
            emoji: true,
        },
        // 简洁：最少装饰，无横线、无底色、表格只留表头线
        Theme {
            id: "minimal".into(),
            name: "简洁".into(),
            page: PageStyle { paper: "a4".into(), margin_top: 2.5, margin_bottom: 2.5, margin_x: 3.2 },
            body: BodyStyle {
                font: body_fonts(),
                size_pt: 11.0,
                leading_em: 0.85,
                justify: false,
                color: "#2b2b2b".into(),
            },
            heading: HeadingStyle {
                font: body_fonts(),
                size_scale: 1.35,
                scale_step: 0.12,
                weight: 600,
                color: "#2b2b2b".into(),
                space_above_em: 1.6,
                space_below_em: 0.5,
                rule_under_h1: false,
            },
            code: CodeStyle {
                font: vec![MONO.into(), CJK_SERIF.into()],
                size_pt: 9.5,
                background: "".into(),
                radius_pt: 0.0,
            },
            table: TableStyle::Minimal,
            emoji: true,
        },
    ]
}

pub fn by_id(id: &str) -> Theme {
    presets()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap_or_else(|| presets().remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_unique_ids() {
        let ps = presets();
        let mut ids: Vec<_> = ps.iter().map(|t| t.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), ps.len(), "主题 id 必须唯一");
    }

    #[test]
    fn unknown_id_falls_back_instead_of_panicking() {
        assert_eq!(by_id("does-not-exist").id, "academic");
    }

    /// 三个主题必须是**同一结构的不同取值** —— 若哪天有人给某个主题加了分支或独占字段，
    /// 这条会提醒他：加字段、不加分支。
    #[test]
    fn presets_differ_only_in_values_not_in_shape() {
        let ps = presets();
        for t in &ps {
            let v = serde_json::to_value(t).unwrap();
            let keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
            let base: Vec<_> = serde_json::to_value(&ps[0]).unwrap()
                .as_object().unwrap().keys().cloned().collect();
            assert_eq!(keys, base, "主题 {} 的字段集合与其他不一致", t.id);
        }
        // 且它们的取值确实不同（否则「三个主题」名不副实）
        assert_ne!(ps[0].heading.color, ps[1].heading.color);
        assert_ne!(ps[0].table, ps[2].table);
    }

    #[test]
    fn theme_roundtrips_through_json() {
        // 配置要经 sys.inputs 以 JSON 进 Typst，序列化必须稳
        for t in presets() {
            let s = serde_json::to_string(&t).unwrap();
            let back: Theme = serde_json::from_str(&s).unwrap();
            assert_eq!(back, t);
        }
    }
}
