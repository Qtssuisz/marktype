import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { save, open, confirm } from "@tauri-apps/plugin-dialog";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";

/** 主题 = 一套样式配置的取值。前端只把它渲染成下拉框；将来「逐项自定义」
 *  也只是把这份数据做成可编辑表单，渲染路径不用动。 */
interface Theme {
  id: string;
  name: string;
}

interface DocStatus {
  path: string | null;
  file_name: string | null;
  /** 有文件且相对磁盘有改动 → ⌘S / badge */
  has_unsaved_file_changes: boolean;
  /** 退出会丢东西（含没落盘的内存内容）→ 退出确认。语义不同，别合并。 */
  has_discardable_content: boolean;
  externally_modified: boolean;
}

interface Preview {
  total: number;
  first: number;
  pages: string[];
  compile_ms: number;
}

const SAMPLE = `# 中文标题 🎉

把 AI 生成的 Markdown 粘进来，右边就是**排好版、分好页**的样子 —— 与导出的 PDF 同一个引擎、同一次编译。

行内公式 $E = mc^2$，块级公式：

$$\\int_0^\\infty e^{-x^2} dx = \\frac{\\sqrt{\\pi}}{2}$$

| 路径 | 方法 | 说明 |
|---|---|---|
| /api/im/conversation/take | POST | 接入会话 |

\`\`\`python
def hello():
    print("你好 🚀")
\`\`\`

> 引用块，~~删除线~~，以及长 URL https://example.com/a/b?q=xxxx&r=yyyy
`;

const statusEl = document.querySelector<HTMLSpanElement>("#status")!;
const docEl = document.querySelector<HTMLSpanElement>("#doc")!;
const dirtyEl = document.querySelector<HTMLSpanElement>("#dirty")!;
const openBtn = document.querySelector<HTMLButtonElement>("#open")!;
const themeSel = document.querySelector<HTMLSelectElement>("#theme")!;
const saveBtn = document.querySelector<HTMLButtonElement>("#save")!;
const pagesEl = document.querySelector<HTMLDivElement>("#pages")!;
const exportBtn = document.querySelector<HTMLButtonElement>("#export")!;

let renderToken = 0;
let themeId = "academic";

function applyStatus(st: DocStatus) {
  docEl.textContent = st.file_name ?? "未打开文件（内容仅在内存中）";
  // badge 与保存按钮挂 has_unsaved_file_changes；退出拦截在 Rust 侧挂
  // has_discardable_content —— 两者语义不同，见 doc_state.rs 的注释。
  dirtyEl.hidden = !st.has_unsaved_file_changes;
  saveBtn.disabled = !st.has_unsaved_file_changes;
}

/** 每次改动都推给后端：退出拦截要在 Rust 侧同步判断当前正文。 */
async function pushContent(md: string) {
  try {
    applyStatus(await invoke<DocStatus>("update_content", { content: md }));
  } catch { /* 状态同步失败不该打断编辑 */ }
}

/** 一次只取一个窗口的页，不是全部：实测 17 页的 SVG 总量 4.6MB，
 *  编译只要 88ms，真正卡的是把它整个塞过 IPC 再让 WebView 解析 DOM。 */
const PAGE_WINDOW = 4;

async function render(md: string) {
  const token = ++renderToken;
  statusEl.textContent = "渲染中…";
  const t0 = performance.now();
  try {
    const res = await invoke<Preview>("render_preview", {
      markdown: md,
      themeId,
      first: 0,
      count: PAGE_WINDOW,
    });
    if (token !== renderToken) return; // 已被新一轮取代，丢弃

    pagesEl.innerHTML = res.pages.join("");
    const total = Math.round(performance.now() - t0);
    statusEl.textContent =
      `${res.total} 页 · 编译 ${res.compile_ms}ms · 端到端 ${total}ms` +
      (res.total > res.pages.length ? ` · 已显示前 ${res.pages.length} 页` : "");
  } catch (e) {
    if (token !== renderToken) return;
    pagesEl.innerHTML = `<pre class="err">${String(e)}</pre>`;
    statusEl.textContent = "渲染失败";
  }
}

let debounce: number | undefined;
const view = new EditorView({
  state: EditorState.create({
    doc: SAMPLE,
    extensions: [
      lineNumbers(),
      highlightActiveLine(),
      history(),
      keymap.of([...defaultKeymap, ...historyKeymap]),
      markdown(),
      EditorView.lineWrapping,
      EditorView.updateListener.of((u) => {
        if (!u.docChanged) return;
        const md = u.state.doc.toString();
        pushContent(md);
        window.clearTimeout(debounce);
        debounce = window.setTimeout(() => render(md), 300);
      }),
    ],
  }),
  parent: document.querySelector<HTMLDivElement>("#editor")!,
});

exportBtn.addEventListener("click", async () => {
  const path = await save({
    defaultPath: "untitled.pdf",
    filters: [{ name: "PDF", extensions: ["pdf"] }],
  });
  if (!path) return;
  exportBtn.disabled = true;
  statusEl.textContent = "导出中…";
  try {
    // 与预览同一主题、同一条编译路径 —— 导出即所见
    const bytes = await invoke<number>("export_pdf", {
      markdown: view.state.doc.toString(),
      themeId,
      path,
    });
    statusEl.textContent = `已导出 ${(bytes / 1024).toFixed(0)} KB → ${path}`;
  } catch (e) {
    statusEl.textContent = `导出失败: ${String(e)}`;
  } finally {
    exportBtn.disabled = false;
  }
});

async function doOpen() {
  const picked = await open({ filters: [{ name: "Markdown", extensions: ["md", "markdown"] }] });
  if (typeof picked !== "string") return;
  try {
    const [content, st] = await invoke<[string, DocStatus]>("open_file", { path: picked });
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: content } });
    applyStatus(st);
    render(content);
  } catch (e) {
    statusEl.textContent = String(e);
  }
}

async function doSave() {
  let path: string | null = null;
  const st = await invoke<DocStatus>("update_content", { content: view.state.doc.toString() });
  if (!st.path) {
    path = await save({ defaultPath: "untitled.md", filters: [{ name: "Markdown", extensions: ["md"] }] });
    if (!path) return;
  } else if (st.externally_modified) {
    // 别静默吃掉别的编辑器的改动
    const ok = await confirm(
      `${st.file_name} 在你打开之后被其他程序改过。继续保存会用这里的内容整个覆盖磁盘上的版本。`,
      { title: "文件已被其他程序修改", kind: "warning", okLabel: "覆盖", cancelLabel: "取消" },
    );
    if (!ok) return;
    try {
      applyStatus(await invoke<DocStatus>("save_file", { path: null, force: true }));
      statusEl.textContent = "已保存（覆盖了外部改动）";
    } catch (e) { statusEl.textContent = String(e); }
    return;
  }
  try {
    applyStatus(await invoke<DocStatus>("save_file", { path, force: false }));
    statusEl.textContent = "已保存";
  } catch (e) {
    statusEl.textContent = String(e);
  }
}

// 退出拦截：Rust 侧只负责拦下（挂 has_discardable_content）并发事件过来，
// 确认框由这里弹 —— 在 Rust 的退出回调里弹原生框实测不显示，见 lib.rs run() 的注释。
listen("confirm-discard", async () => {
  const ok = await confirm("退出会丢弃这些内容，且无法恢复。", {
    title: "有未保存的内容",
    kind: "warning",
    okLabel: "仍要退出",
    cancelLabel: "取消",
  });
  if (ok) await invoke("force_quit");
});

openBtn.addEventListener("click", doOpen);
saveBtn.addEventListener("click", doSave);
window.addEventListener("keydown", (e) => {
  if ((e.metaKey || e.ctrlKey) && e.key === "s") { e.preventDefault(); doSave(); }
});

async function initThemes() {
  const themes = await invoke<Theme[]>("list_themes");
  themeSel.innerHTML = themes
    .map((t) => `<option value="${t.id}">${t.name}</option>`)
    .join("");
  themeSel.value = themeId;
  themeSel.addEventListener("change", () => {
    themeId = themeSel.value;
    render(view.state.doc.toString());
  });
}

initThemes();
pushContent(SAMPLE);
render(SAMPLE);
