import { useEffect, useRef } from "react";
import { Compartment, EditorState } from "@codemirror/state";
import {
  EditorView,
  drawSelection,
  dropCursor,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { HighlightStyle, bracketMatching, syntaxHighlighting } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";
import { loadLanguageSupport, shouldHighlight } from "../lib/fileLanguage";

const editorTheme = EditorView.theme(
  {
    "&": {
      height: "100%",
      backgroundColor: "var(--color-surface)",
      color: "var(--color-ink)",
      fontSize: "12px",
    },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": {
      fontFamily: "var(--font-mono)",
      lineHeight: "20px",
    },
    ".cm-content": {
      padding: "10px 0",
      caretColor: "var(--color-ink)",
    },
    ".cm-line": { padding: "0 12px" },
    ".cm-gutters": {
      paddingTop: "10px",
      backgroundColor: "var(--color-panel)",
      borderRight: "1px solid var(--color-line)",
      color: "var(--color-faint)",
    },
    ".cm-lineNumbers .cm-gutterElement": {
      minWidth: "34px",
      padding: "0 8px 0 0",
      fontSize: "11px",
    },
    ".cm-activeLine": { backgroundColor: "var(--editor-active-line)" },
    ".cm-activeLineGutter": {
      backgroundColor: "var(--editor-active-line-gutter)",
      color: "var(--color-ink-soft)",
    },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground":
      {
        backgroundColor: "var(--editor-selection)",
      },
    ".cm-content ::selection": { backgroundColor: "transparent" },
    ".cm-matchingBracket": {
      backgroundColor: "var(--editor-matching)",
      outline: "1px solid var(--editor-matching-outline)",
    },
    ".cm-cursor": { borderLeftColor: "var(--color-ink)" },
  },
  { dark: false },
);

const highlightStyle = HighlightStyle.define([
  {
    tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.definitionKeyword, t.operatorKeyword],
    color: "var(--editor-keyword)",
  },
  { tag: [t.string, t.special(t.string), t.character], color: "var(--editor-string)" },
  { tag: [t.regexp], color: "var(--editor-regexp)" },
  { tag: [t.number, t.integer, t.float, t.bool, t.null, t.atom], color: "var(--editor-number)" },
  {
    tag: [t.comment, t.lineComment, t.blockComment, t.docComment],
    color: "var(--editor-comment)",
    fontStyle: "italic",
  },
  {
    tag: [t.function(t.variableName), t.function(t.propertyName), t.labelName],
    color: "var(--editor-function)",
  },
  { tag: [t.typeName, t.className, t.namespace, t.standard(t.tagName)], color: "var(--editor-type)" },
  {
    tag: [t.propertyName, t.attributeName, t.tagName, t.definition(t.propertyName)],
    color: "var(--editor-property)",
  },
  { tag: [t.operator, t.derefOperator], color: "var(--editor-operator)" },
  { tag: [t.meta, t.processingInstruction], color: "var(--editor-meta)" },
  { tag: [t.attributeValue], color: "var(--editor-string)" },
  { tag: [t.heading], color: "var(--editor-heading)", fontWeight: "600" },
  { tag: [t.strong], fontWeight: "600" },
  { tag: [t.emphasis], fontStyle: "italic" },
  { tag: [t.link, t.url], color: "var(--editor-function)", textDecoration: "underline" },
  { tag: [t.invalid], color: "var(--editor-invalid)" },
]);

interface CodeEditorProps {
  path: string;
  value: string;
  ariaLabel: string;
  onChange: (value: string) => void;
}

export function CodeEditor({ path, value, ariaLabel, onChange }: CodeEditorProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onChangeRef = useRef(onChange);
  onChangeRef.current = onChange;

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    const language = new Compartment();
    const view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          lineNumbers(),
          highlightActiveLine(),
          highlightActiveLineGutter(),
          history(),
          drawSelection(),
          dropCursor(),
          bracketMatching(),
          keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]),
          syntaxHighlighting(highlightStyle),
          EditorView.contentAttributes.of({
            "aria-label": ariaLabel,
            spellcheck: "false",
            autocapitalize: "off",
            autocorrect: "off",
          }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) onChangeRef.current(update.state.doc.toString());
          }),
          editorTheme,
          language.of([]),
        ],
      }),
    });
    view.scrollDOM.classList.add("scroll-thin");
    viewRef.current = view;

    let cancelled = false;
    if (shouldHighlight(value)) {
      void loadLanguageSupport(path).then((support) => {
        if (cancelled || !support) return;
        view.dispatch({ effects: language.reconfigure(support) });
      });
    }

    return () => {
      cancelled = true;
      viewRef.current = null;
      view.destroy();
    };
    // path 变化时父组件通过 key 重建编辑器，这里只保证初次挂载配置一致
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current === value) return;
    view.dispatch({ changes: { from: 0, to: current.length, insert: value } });
  }, [value]);

  return <div ref={hostRef} className="code-editor min-h-0 min-w-0 flex-1 overflow-hidden" />;
}
