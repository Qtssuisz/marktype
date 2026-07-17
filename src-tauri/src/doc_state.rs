//! 文档状态与「脏」的两个概念。
//!
//! ⚠️ **这两个概念绝不能合并成一个** —— 前身（MarkdownToPDF）最阴的一个 bug 就是把它们
//! 合成单个 `isDirty` 并硬编码 `fileURL != nil`：结果「即时输入」页（内容只在内存里、
//! 还没落盘）**永远不算脏**，于是所有挂在它上面的保护（退出确认、清空确认、保存 badge）
//! 对那一页**静默失效**。用户敲了两千字，误点清空或直接 ⌘Q，全没了，而且没有任何提示。
//!
//! 分界线：
//! - `has_unsaved_file_changes` —— 有文件、且相对磁盘有改动。管 ⌘S 与保存 badge。
//! - `has_discardable_content` —— 现在退出/清空会不会丢东西。**没落盘的内存内容也算**。
//!   管退出拦截与清空确认。
//!
//! **退出拦截必须挂 `has_discardable_content`**，挂错成 `has_unsaved_file_changes`
//! 就等于把前身那个 bug 原样搬过来。

use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Debug, Default)]
pub struct Document {
    /// None = 内容只在内存里，还没有对应文件（粘进来就用的典型场景）。
    pub path: Option<PathBuf>,
    /// 磁盘上那份的内容快照。`path` 为 None 时无意义。
    pub saved_content: String,
    pub content: String,
    /// 打开/保存时记下的 mtime，用于外部修改检测。
    pub known_mtime: Option<SystemTime>,
}

impl Document {
    /// 有文件、且相对磁盘有改动 → ⌘S 可用、显示「未保存」badge。
    pub fn has_unsaved_file_changes(&self) -> bool {
        self.path.is_some() && self.content != self.saved_content
    }

    /// 现在退出/清空会不会丢东西。
    ///
    /// 没有文件时，只要正文非空就算会丢 —— 因为它无处可存，关掉就是永久没了。
    /// 这正是前身漏掉的那一半。
    pub fn has_discardable_content(&self) -> bool {
        match self.path {
            Some(_) => self.content != self.saved_content,
            None => !self.content.trim().is_empty(),
        }
    }

    pub fn mark_saved(&mut self, mtime: SystemTime) {
        self.saved_content = self.content.clone();
        self.known_mtime = Some(mtime);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **回归测试**：前身正是在这里丢的数据 —— 内联页（无文件）敲了内容，
    /// `isDirty` 因为硬编码 `fileURL != nil` 返回 false，退出拦截直接放行。
    #[test]
    fn inline_page_with_content_is_discardable_even_though_no_file_changes() {
        let doc = Document {
            path: None,
            content: "用户敲了两千字，还没存成文件".into(),
            ..Default::default()
        };

        assert!(
            !doc.has_unsaved_file_changes(),
            "没有文件，谈不上『相对磁盘有改动』—— ⌘S / badge 不该亮"
        );
        assert!(
            doc.has_discardable_content(),
            "但退出就会永久丢掉它 —— 退出拦截必须拦住。前身就是这里漏的。"
        );
    }

    #[test]
    fn inline_page_blank_is_not_discardable() {
        let doc = Document { path: None, content: "   \n  ".into(), ..Default::default() };
        assert!(!doc.has_discardable_content(), "空白内容不该在退出时烦用户");
    }

    #[test]
    fn opened_file_untouched_is_clean_on_both_counts() {
        let doc = Document {
            path: Some("/tmp/a.md".into()),
            saved_content: "SAME".into(),
            content: "SAME".into(),
            known_mtime: None,
        };
        assert!(!doc.has_unsaved_file_changes());
        assert!(!doc.has_discardable_content());
    }

    #[test]
    fn opened_file_edited_is_dirty_on_both_counts() {
        let doc = Document {
            path: Some("/tmp/a.md".into()),
            saved_content: "OLD".into(),
            content: "NEW".into(),
            known_mtime: None,
        };
        assert!(doc.has_unsaved_file_changes(), "⌘S 该亮");
        assert!(doc.has_discardable_content(), "退出该拦");
    }

    /// 两个概念必须能分开取值 —— 若哪天有人「顺手统一」成一个，这条会红。
    #[test]
    fn the_two_concepts_are_not_interchangeable() {
        let inline = Document { path: None, content: "x".into(), ..Default::default() };
        assert_ne!(
            inline.has_unsaved_file_changes(),
            inline.has_discardable_content(),
            "内联页上两者必须取值不同；合并成一个概念就会重蹈前身覆辙"
        );
    }

    #[test]
    fn mark_saved_clears_both() {
        let mut doc = Document {
            path: Some("/tmp/a.md".into()),
            saved_content: "OLD".into(),
            content: "NEW".into(),
            known_mtime: None,
        };
        doc.mark_saved(SystemTime::now());
        assert!(!doc.has_unsaved_file_changes());
        assert!(!doc.has_discardable_content());
    }
}
