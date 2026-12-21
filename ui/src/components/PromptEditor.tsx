import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { EditorState } from "@codemirror/state";
import { Decoration, EditorView, keymap, MatchDecorator, ViewPlugin, type DecorationSet, type ViewUpdate } from "@codemirror/view";
import { useEffect, useRef } from "react";

export const VARS = ["free", "total", "target", "low", "critical", "disk_snapshot", "protected", "os"];

const names = new MatchDecorator({
  regexp: /\{(\w+)\}/g,
  // A name Freeboard does not know reaches the agent as typed; show that.
  decoration: (m) => Decoration.mark({ class: VARS.includes(m[1]) ? "pv" : "pv no" }),
});
const highlight = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(v: EditorView) {
      this.decorations = names.createDeco(v);
    }
    update(u: ViewUpdate) {
      this.decorations = names.updateDeco(u, this.decorations);
    }
  },
  { decorations: (p) => p.decorations },
);

/** Give `text` a new identity to replace what is being edited. */
export function PromptEditor({ text, label, change, bind }: { text: { value: string }; label: string; change: (v: string) => void; bind: (insert: (s: string) => void) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView>(null);
  const cb = useRef(change);
  cb.current = change;
  useEffect(() => {
    const v = new EditorView({
      parent: box.current!,
      state: EditorState.create({
        doc: text.value,
        extensions: [
          history(), keymap.of([...defaultKeymap, ...historyKeymap]), EditorView.lineWrapping, highlight,
          EditorView.contentAttributes.of({ "aria-label": label, spellcheck: "false", tabindex: "0" }),
          EditorView.updateListener.of((u) => u.docChanged && cb.current(u.state.doc.toString())),
        ],
      }),
    });
    view.current = v;
    bind((s) => {
      v.dispatch(v.state.replaceSelection(s));
      v.focus();
    });
    return () => v.destroy();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [text, label]);
  return <div className="editor" ref={box} />;
}
