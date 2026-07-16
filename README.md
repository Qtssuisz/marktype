# Marktype

**把 AI 生成的 Markdown 变成一份体面的 PDF。所见即所得、分页不翻车、下载即用、中文优先。**

> 状态：早期开发中（M0 技术验证已通过，见下）。还不能用。

---

## 为什么又造一个轮子

AI 现在产出的文档基本都是 Markdown，但要把它变成一份能发出去的 PDF，现有工具都在一条鸿沟的两端做了取舍：

- **浏览器 / Chromium 系**（Typora、各种在线工具、AI 桌面端的内置导出）：中文和 emoji 天生就对，但**分页是致命伤**——表格跨页断裂、标题吊在页底、图片被腰斩。CSS 的分页控制在真实引擎里常被无视。
- **LaTeX / pandoc 系**（Zettlr、Obsidian+Pandoc）：排版质量天花板最高，但要装 pandoc + 几百 MB 的 TeX、字体得手配、**emoji 会被静默丢弃**。等于把「装环境」甩给用户。

两难的根源是：**要预览和 PDF 长得一样就得同引擎（Chromium），分页就烂；要分页好就得上 TeX，预览必然是另一套引擎。**

Marktype 用同一个引擎（[Typst](https://typst.app)）同时驱动预览和导出，绕开了这个取舍。

## 怎么做到的

```
Markdown ──cmarker──▶ Typst ──▶ 页级预览
                           └──▶ PDF（同一引擎）
```

- **[Typst](https://typst.app)** — Rust 写的现代排版系统，不需要 LaTeX，分页/禁则/CJK 够用，比 XeLaTeX 快约 27×。
- **[cmarker](https://typst.app/universe/package/cmarker/)** — 在 Typst 内部用纯 Rust 解析 Markdown，全程不碰 pandoc。
- **[Tauri v2](https://v2.tauri.app)** — 用系统 WebView，不打包 Chromium，一套代码覆盖 macOS / Windows / Linux。

排版引擎直接编译进 app，**用户不需要装任何东西**。

## 和别人的区别

| | Marktype | Typora | Obsidian+Pandoc | 在线工具 |
|---|---|---|---|---|
| 页级所见即所得 | ✅ 同引擎 | ⚠️ 近似 | ❌ | ❌ |
| 分页不翻车 | ✅ | ❌ | ✅ | ❌ |
| 下载即用 | ✅ | ✅ | ❌ 装 TeX | ✅ |
| 中文优先 | ✅ | ✅ | ⚠️ 需配 | ⚠️ |
| emoji 不丢 | ✅ | ✅ | ❌ | ✅ |
| 开源 | ✅ | ❌ | 部分 | ❌ |

## 不做什么

- 不做通用 Markdown 笔记 / 知识库（那是 Obsidian 的地盘）
- 不做协作 / 云同步
- 不追求与 Word 的双向转换

## M0 技术验证结论

开工前先跑通了链路，实测结果（typst 0.15.0 / cmarker 0.1.6 / mitex 0.2.7）：

| 项目 | 结论 |
|---|---|
| md → cmarker → typst → PDF | ✅ 通 |
| 彩色 emoji | ✅ **原生**（Typst 直接嵌入彩色字体，LaTeX 系做不到） |
| 中文 / 表格 / 嵌套列表 / 代码高亮 / 引用 / 长 URL / 删除线 | ✅ |
| 数学公式 | ⚠️ cmarker 默认不管，须挂 mitex |
| typst 作为 Rust crate 嵌入 | ✅ 0.15 与 CLI 同版本 |

**已知的坑（全是实测踩出来的，写在这里免得重复踩）：**

1. **mitex 0.2.5 在 typst 0.15 上直接编译失败**（`unknown variable: kai`，错在 mitex 自己的 spec 里），0.2.7 才行。包版本组合很脆，必须锁死。
2. **cmarker / mitex 默认从网上下载**，必须 vendor。用 `typst-as-lib` 的 `FileSystemResolver` 时注意：**`new(path)` 设的只是普通文件的 root，包解析要另外调 `.local_package_root(path)`**。漏了它会**静默回退**到 `~/Library/Application Support/typst/packages` 去联网 —— 不报错、不提示，只有在干净机器上才暴露。这个静默回退很阴。
3. **typst crate 不会自动扫系统字体**（CLI 才会）。字体必须显式喂进去 —— 这就是「随包内置字体」的技术根源，不内置就渲染不出中文。
4. **必须额外喂数学字体**，否则**所有公式都是豆腐块**（□ = □□²）。实测：只喂中文 + 正文字体时公式全丢，加上 `typst-assets`（带 New Computer Modern Math）后恢复。CLI 自带所以不暴露，crate 路径会。
5. **不能用变量字体**。`NotoSerifSC[wght].ttf` 的 `wght` 轴 `default=200`，而 **Typst 不做变量轴实例化**，只认默认实例 → 整篇正文都是 ExtraLight。在模板里写 `weight: 400` **无效**（实测 PDF 字节数一字未变）。必须用静态字重的 `.otf`。
6. **CJK 的 Regular 和 Bold 要分别喂**。Typst **不给 CJK 合成假粗**：只喂 Regular 的话，一级标题和 `**中文粗体**` 会**静默**渲染成常规字重。拉丁文因为 typst-assets 自带 NewCM-Bold 所以正常 —— 中英对照才看得出来，很容易漏。

**注入安全边界**：markdown 经 `sys.inputs` 传进 Typst，**不是拼进源码字符串**。拼字符串的话用户正文里一个 `"` 或 `\` 就能把编译搞炸（或更糟：注入 Typst 代码）。

## 体积

当前二进制约 115MB，其中 **58MB 是内置字体**（CJK Regular/Bold 各 24MB + Noto Color Emoji 10MB）。

CJK 字体**没法按文档 subset** —— 通用工具里任何文档都可能用到任何汉字，不像拉丁字体可以只留用到的字形。所以「10–20MB」对内置中文字体的方案本就不现实。可行路径（M3 再碰）：换本身更小的中文字体（如霞鹜文楷正文版），或内置常用字子集（GB2312 覆盖 99% 日常）+ 缺字回退系统字体。

现实目标：**几十 MB 量级**。对比 pandoc 180MB + MacTeX 9.4GB，这已经是决定性胜利。

## License

MIT
