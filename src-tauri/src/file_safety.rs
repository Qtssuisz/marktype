//! 保存用户文件的安全不变量。
//!
//! 这套东西**每一条都对应一个实测出来的真实数据丢失 bug** —— 不是理论防御。
//! 出处见 MarkdownToPDF（SwiftUI 前身）的 CLAUDE.md「File safety invariants」。
//! 改动这里之前先读完注释，每条都有人（我）真的丢过东西。

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug)]
pub enum SaveError {
    /// 文件只读。用户 chmod 444 / Finder 勾了「锁定」表达的就是「别动它」。
    NotWritable(PathBuf),
    /// 打开之后被别的程序改过。直接写会静默吃掉对方的改动。
    ExternallyModified,
    Io(io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::NotWritable(p) => write!(
                f,
                "文件只读，无法保存：{}\n\n它可能被 Finder「显示简介」勾了「锁定」，或权限被设成了只读。",
                p.display()
            ),
            SaveError::ExternallyModified => write!(f, "文件在你打开之后被其他程序修改过"),
            SaveError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> Self {
        SaveError::Io(e)
    }
}

/// 解析软链，拿到真正要写的那个文件。
///
/// **读跟随软链、写不跟随** —— 这个不对称是最恶劣的一条：`rename()` 作用于软链**本身**，
/// 于是软链被替换成普通文件、真身停在旧内容，而 UI 还显示「已保存」。dotfiles / Obsidian
/// vault / Dropbox 转接这类布局极常见，用户会在很久以后才发现两边分叉，且届时已分不清
/// 哪份是对的。
///
/// 文件还不存在（另存为）时 canonicalize 会失败，退回到「解析父目录 + 拼文件名」。
fn resolve_target(path: &Path) -> io::Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(p) => Ok(p),
        Err(_) => {
            let parent = path.parent().unwrap_or(Path::new("."));
            let name = path
                .file_name()
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "路径没有文件名"))?;
            Ok(fs::canonicalize(parent)?.join(name))
        }
    }
}

fn is_writable(path: &Path, meta: &fs::Metadata) -> bool {
    if !meta.permissions().readonly() {
        return true;
    }
    let _ = path;
    false
}

/// 目标有几个硬链接指着同一个 inode。
#[cfg(unix)]
fn link_count(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.nlink()
}
#[cfg(not(unix))]
fn link_count(_meta: &fs::Metadata) -> u64 {
    1
}

/// 把原文件的扩展属性搬到新文件上。
///
/// Foundation 的 `replaceItemAt` 会自动做这件事，Rust 没有等价物，只能手工搬。
/// 不搬的话，原子写换 inode 会**抹掉 Finder 标签、Spotlight 注释、以及 Hazel /
/// DEVONthink / Obsidian 插件挂在 xattr 上的数据**。
#[cfg(unix)]
fn copy_xattrs(from: &Path, to: &Path) {
    let Ok(names) = xattr::list(from) else { return };
    for name in names {
        if let Ok(Some(value)) = xattr::get(from, &name) {
            // 单条失败不该让整个保存失败 —— 有些属性是系统保留的、写不回去。
            let _ = xattr::set(to, &name, &value);
        }
    }
}
#[cfg(not(unix))]
fn copy_xattrs(_from: &Path, _to: &Path) {}

/// 磁盘上的文件在 `known` 之后被改过吗。
pub fn is_externally_modified(path: &Path, known: SystemTime) -> bool {
    let Ok(target) = resolve_target(path) else { return false };
    let Ok(meta) = fs::metadata(&target) else { return false };
    let Ok(current) = meta.modified() else { return false };
    current > known
}

/// 保存正文，返回写入后的 mtime（调用方要记下来做下一次的外部修改检测）。
///
/// `known_mtime` 传 `Some` 时会做外部修改检测；`force` 为 true 表示用户已在冲突对话框里
/// 明确选择覆盖。
pub fn save(
    path: &Path,
    content: &str,
    known_mtime: Option<SystemTime>,
    force: bool,
) -> Result<SystemTime, SaveError> {
    let target = resolve_target(path)?;

    let existing = fs::metadata(&target).ok();

    if let Some(meta) = &existing {
        if !is_writable(&target, meta) {
            return Err(SaveError::NotWritable(target));
        }
        if !force {
            if let (Some(known), Ok(current)) = (known_mtime, meta.modified()) {
                if current > known {
                    return Err(SaveError::ExternallyModified);
                }
            }
        }
    }

    write_preserving_metadata(&target, content, existing.as_ref())?;

    let meta = fs::metadata(&target)?;
    Ok(meta.modified()?)
}

/// vim 的 `backupcopy=auto` 策略。
///
/// 默认走「临时文件 + rename」：原子，崩溃不会留下半截文件。但 rename **必然换 inode**，
/// 目标若有其他硬链接指着同一个 inode，那些路径就被甩在旧内容上、关系静默解除。
///
/// 所以检测到 `nlink > 1` 时改为**原地写**，inode 不变，硬链接全保住。代价是原地写不原子
/// （断电/内核 panic 可能留半截）。这个代价只落在「有硬链接」这条罕见路径上，普通文件仍走
/// 原子替换 —— 不是全局降级。vim 默认就是这么取舍的（实测：vim 写硬链接文件后 inode 不变，
/// 写软链后真身被更新且软链保留）。
fn write_preserving_metadata(
    target: &Path,
    content: &str,
    existing: Option<&fs::Metadata>,
) -> io::Result<()> {
    let link_count = existing.map(link_count).unwrap_or(1);
    if link_count > 1 {
        return fs::write(target, content);
    }

    let dir = target.parent().unwrap_or(Path::new("."));
    let staging = dir.join(format!(".marktype-{}.tmp", std::process::id()));

    let result = (|| -> io::Result<()> {
        fs::write(&staging, content)?;
        if let Some(meta) = existing {
            // 权限也要搬：不搬的话 600 的文件会变成 umask 决定的默认权限。
            fs::set_permissions(&staging, meta.permissions())?;
            copy_xattrs(target, &staging);
        }
        fs::rename(&staging, target)
    })();

    if result.is_err() {
        let _ = fs::remove_file(&staging);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// 每个用例一个独立目录，避免相互干扰。
    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("marktype-test-{}-{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// 软链：读跟随、写不跟随。不解析的话软链会被替换成普通文件、真身停在旧内容。
    #[test]
    fn symlink_is_written_through_to_the_real_file() {
        let d = tmpdir("symlink");
        let real = d.join("real.md");
        let link = d.join("link.md");
        fs::write(&real, "ORIGINAL").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        save(&link, "EDITED", None, false).unwrap();

        assert_eq!(fs::read_to_string(&real).unwrap(), "EDITED", "真身必须被更新");
        assert!(
            fs::symlink_metadata(&link).unwrap().file_type().is_symlink(),
            "软链必须还是软链，不能被替换成普通文件"
        );
    }

    /// 硬链接：rename 换 inode 会把其他链接甩在旧内容上。nlink>1 时必须原地写。
    #[test]
    fn hard_links_survive_and_inode_is_stable() {
        let d = tmpdir("hardlink");
        let a = d.join("a.md");
        let b = d.join("b.md");
        fs::write(&a, "ORIGINAL").unwrap();
        fs::hard_link(&a, &b).unwrap();
        let ino_before = fs::metadata(&a).unwrap().ino();

        save(&a, "EDITED", None, false).unwrap();

        assert_eq!(fs::metadata(&a).unwrap().ino(), ino_before, "inode 不能变");
        assert_eq!(fs::read_to_string(&b).unwrap(), "EDITED", "另一条硬链接必须看到新内容");
    }

    /// 普通文件仍走原子替换，且扩展属性（Finder 标签等）不能丢。
    #[test]
    fn plain_file_keeps_xattrs() {
        let d = tmpdir("xattr");
        let f = d.join("x.md");
        fs::write(&f, "ORIGINAL").unwrap();
        xattr::set(&f, "user.marktype.test", b"keepme").unwrap();

        save(&f, "EDITED", None, false).unwrap();

        assert_eq!(fs::read_to_string(&f).unwrap(), "EDITED");
        let got = xattr::get(&f, "user.marktype.test").unwrap();
        assert_eq!(got.as_deref(), Some(&b"keepme"[..]), "xattr 必须被搬过去");
    }

    /// chmod 444 表达的是「别动它」。rename 只要目录可写就能绕过，必须显式拒绝。
    #[test]
    fn readonly_file_is_refused_not_silently_overwritten() {
        let d = tmpdir("readonly");
        let f = d.join("ro.md");
        fs::write(&f, "ORIGINAL").unwrap();
        let mut perms = fs::metadata(&f).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&f, perms).unwrap();

        let err = save(&f, "EDITED", None, false).unwrap_err();
        assert!(matches!(err, SaveError::NotWritable(_)), "应拒绝，实际: {err:?}");
        assert_eq!(fs::read_to_string(&f).unwrap(), "ORIGINAL", "内容不能被改");
    }

    /// 外部程序改过文件后，未经确认不能静默覆盖。
    #[test]
    fn external_modification_is_detected_and_blocks_save() {
        let d = tmpdir("external");
        let f = d.join("e.md");
        fs::write(&f, "ORIGINAL").unwrap();
        let known = fs::metadata(&f).unwrap().modified().unwrap();

        // 模拟别的编辑器改了它（mtime 分辨率有限，睡一下确保时间戳前进）
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(&f, "CHANGED BY SOMEONE ELSE").unwrap();

        assert!(is_externally_modified(&f, known), "必须能检测到外部修改");

        let err = save(&f, "MINE", Some(known), false).unwrap_err();
        assert!(matches!(err, SaveError::ExternallyModified), "应拦下，实际: {err:?}");
        assert_eq!(
            fs::read_to_string(&f).unwrap(),
            "CHANGED BY SOMEONE ELSE",
            "对方的改动不能被吃掉"
        );

        // 用户在冲突对话框里明确选了覆盖 → 放行
        save(&f, "MINE", Some(known), true).unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "MINE");
    }

    /// 软链 + 真身还有硬链接：两个机制要能叠加。
    #[test]
    fn symlink_to_hardlinked_file_preserves_both() {
        let d = tmpdir("both");
        let real = d.join("t.md");
        let other = d.join("t2.md");
        let link = d.join("tl.md");
        fs::write(&real, "ORIGINAL").unwrap();
        fs::hard_link(&real, &other).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        save(&link, "EDITED", None, false).unwrap();

        assert_eq!(fs::read_to_string(&other).unwrap(), "EDITED", "硬链接侧要看到新内容");
        assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    }
}
