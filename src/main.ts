import { invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { EditorState } from "@codemirror/state";
import { EditorView, keymap, lineNumbers, highlightActiveLine } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { markdown } from "@codemirror/lang-markdown";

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
const pagesEl = document.querySelector<HTMLDivElement>("#pages")!;
const exportBtn = document.querySelector<HTMLButtonElement>("#export")!;

let renderToken = 0;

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
        window.clearTimeout(debounce);
        debounce = window.setTimeout(() => render(u.state.doc.toString()), 300);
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
    const bytes = await invoke<number>("export_pdf", {
      markdown: view.state.doc.toString(),
      path,
    });
    statusEl.textContent = `已导出 ${(bytes / 1024).toFixed(0)} KB → ${path}`;
  } catch (e) {
    statusEl.textContent = `导出失败: ${String(e)}`;
  } finally {
    exportBtn.disabled = false;
  }
});

render(SAMPLE);
