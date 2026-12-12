# Marktype

**把 AI 生成的 Markdown 变成一份体面的 PDF。所见即所得、分页不翻车、下载即用、中文优先。**

![Marktype](docs/screenshot.png)

> **状态**：核心链路已跑通（粘 md → 页级预览 → 导出 PDF），但**还没正式发布** ——
> 签名/公证待 Apple Developer 账号，暂无可下载的 Release。想试的话见下面「自己构建」。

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

### Tauri 侧的坑（退出拦截，全是实测踩出来的）

7. **⌘Q 不走 `ExitRequested`，也不走 `CloseRequested`**。Tauri 在 macOS 上默认装的菜单里 Quit 是 `PredefinedMenuItem::quit()`，直接调 NSApplication terminate，**两个 handler 一个都不触发**（实测：两处打日志，⌘Q 后一行都没有，进程直接没了）。必须自建菜单、用自定义 `MenuItem` 走 `on_menu_event` 才抢得到。
8. **一旦自建菜单，默认编辑菜单就没了** —— webview 里的 ⌘C/⌘V/⌘Z 会全部失效。必须手工把 undo/redo/cut/copy/paste/select_all 补回来。
9. **不能在退出回调里弹原生对话框**。踩了两次：(a) 回调里直接 `dialog().show()` → 框根本不显示，回调却立刻以 `confirmed=true` 触发 → 「拦截」变成**静默丢弃**，比不拦更糟；(b) 改成开线程 + `blocking_show()` → 框仍不显示，进程被拦住但用户什么也看不到，⌘Q 像是坏了。原因：rfd 要在主线程 present NSAlert，从后台线程调会派发回主线程等待，而主线程此刻正卡在退出流程里。**正解：Rust 只做「拦下 + 发事件」，由 webview 弹确认，用户点了再调 `force_quit`。**

## 零环境是怎么保证的（以及怎么验证）

引擎（typst crate）、字体、@preview 包（cmarker/mitex）**全部编译进二进制**，运行时不读任何外部文件、不联网。收件人不需要装 pandoc / TeX / Typst / 字体。

**发布前必跑** `./scripts/clean-machine-test.sh`：它把 `vendor/` 整个挪走、清掉 typst 缓存、用净化过的 PATH（没有 pandoc/typst/xelatex）跑构建产物，并检查动态库依赖里没有非系统路径。

这不是形式主义 —— 它抓住过一个真实的发布阻塞 bug：包原本用 `env!("CARGO_MANIFEST_DIR")` 解析，**把构建机的绝对路径烤进了产物**，收件人机器上每次渲染都报 `file not found (searched at /Users/<构建者>/...)`，app 完全是死的。这个 bug 在开发机上**永远碰不到**（路径就在那儿），只有干净机器测试才暴露得出来。

## 主题是数据，不是模板

三个内置主题（学术 / 报告 / 简洁）**不是三份硬编码模板，而是同一套样式配置结构的三组取值**（`src-tauri/src/theme.rs` 的 `Theme`）。配置经 `sys.inputs` 以 JSON 进 Typst，模板里没有任何 `if theme == "academic"` 之类的分支。

这是架构决定，不是实现细节：路线图里「用户可视化逐项自定义所有元素」本质就是给这个结构套一个 UI。做成数据，那一步只需加前端；做成三份模板，那一步就得推倒重来。

**新增样式能力时：加配置字段，不加分支。**

单引擎保证配置只应用一次：`render_svg_pages` 和 `render_pdf` 共用 `compile()` 这一个入口，主题在那里喂进去。不存在「预览应用一遍、导出再应用一遍」而对不上的可能。

## 体积

当前二进制约 115MB，其中 **58MB 是内置字体**（CJK Regular/Bold 各 24MB + Noto Color Emoji 10MB）。

CJK 字体**没法按文档 subset** —— 通用工具里任何文档都可能用到任何汉字，不像拉丁字体可以只留用到的字形。所以「10–20MB」对内置中文字体的方案本就不现实。可行路径（M3 再碰）：换本身更小的中文字体（如霞鹜文楷正文版），或内置常用字子集（GB2312 覆盖 99% 日常）+ 缺字回退系统字体。

现实目标：**几十 MB 量级**。对比 pandoc 180MB + MacTeX 9.4GB，这已经是决定性胜利。

## 安装

**要求**：macOS 11+ · Apple Silicon（arm64）

> v1 只出 arm64。手上没有 Intel Mac，不发未经验证的切片 —— universal 与 Windows/Linux
> 等有机器做完整验证时再作为单独一轮补上，不出半拉子产物。

### 从 Release 下载（尚未提供）

签名与公证待 Apple Developer 账号就绪。届时会提供**已公证的 DMG**：拖进 Applications，
双击即开，不需要绕 Gatekeeper。

### 自己构建

```bash
git clone https://github.com/Qtssuisz/marktype.git && cd marktype
npm install
npm run tauri build -- --target aarch64-apple-darwin
# 产物：src-tauri/target/aarch64-apple-darwin/release/bundle/dmg/
```

自己构建的产物是 ad-hoc 签名的，macOS 会拦。打开方式：**系统设置 → 隐私与安全性 →
（下方会出现「已阻止 Marktype」）→ 仍要打开**。
> macOS 15 起，「右键 → 打开」这条老路已经被移除，只能走系统设置。

开发模式：

```bash
npm run tauri dev
npm test                 # Rust 侧全部测试
npm run bench            # 渲染延迟基准（17 页文档全量重编 ~88ms）
```

`bench` 是 `PAGE_WINDOW` 那个设计决策的来源：编译只要 88ms，但 17 页的 SVG 总量 4.6MB，
真正会卡的是把它整个塞过 IPC 再让 WebView 解析 DOM。改动预览窗口大小前先跑一遍。

## 发布流程（维护者）

```bash
./scripts/clean-machine-test.sh      # 「零环境」验证，发布前必跑
./scripts/release-macos.sh --dry-run # 检查签名/公证凭证是否齐全
./scripts/release-macos.sh           # 凭证就位后：构建 + 签名 + 公证 + staple
```

签名需要 **Developer ID Application** 证书（App Store 外分发用，不是 Apple Distribution）。
凭证走环境变量，`--dry-run` 会列出缺哪些。**缺凭证时脚本明确拒绝出货**，不会静默退化成
ad-hoc —— 那样只会产出一个「看起来构建成功、用户却打不开」的 DMG。

## License

MIT
