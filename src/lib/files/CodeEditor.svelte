<script lang="ts">
  import { onMount } from "svelte";
  import { basicSetup } from "codemirror";
  import { Compartment, EditorState, Prec, RangeSet } from "@codemirror/state";
  import { EditorView, GutterMarker, gutter, keymap } from "@codemirror/view";
  import { HighlightStyle, LanguageDescription, syntaxHighlighting } from "@codemirror/language";
  import { languages } from "@codemirror/language-data";
  import { tags as t } from "@lezer/highlight";
  import type { GutterMark } from "../generated/GutterMark";

  let {
    text,
    separator,
    path,
    marks,
    onChange,
    onSave,
  }: {
    /** null keeps the shown state untouched (the panel hides the editor while a non-text tab is active). */
    text: string | null;
    /** Taken from the disk text: a dirty buffer may have no line break left. */
    separator: "\r\n" | "\n";
    path: string;
    marks: GutterMark[];
    onChange(text: string): void;
    onSave(): void;
  } = $props();

  class Bar extends GutterMarker {
    kind: string;
    constructor(kind: string) {
      super();
      this.kind = kind;
    }
    eq(o: Bar) {
      return o.kind === this.kind;
    }
    toDOM() {
      const d = document.createElement("div");
      d.className = `cm-mark-${this.kind}`;
      return d;
    }
  }

  /** Marks are 1-based lines of the loaded text; `deleted` sits on the line after which lines went (0 = top). */
  function marksGutter(ms: GutterMark[]) {
    return gutter({
      class: "cm-marks",
      markers: (v) => {
        const doc = v.state.doc;
        const at = (n: number, kind: string) => new Bar(kind).range(doc.line(Math.min(Math.max(n, 1), doc.lines)).from);
        const ranges = ms.flatMap((m) =>
          m.kind === "deleted"
            ? [at(m.start, "deleted")]
            : Array.from({ length: m.count }, (_, i) => m.start + i)
                .filter((n) => n <= doc.lines)
                .map((n) => at(n, m.kind)),
        );
        return RangeSet.of(ranges, true);
      },
    });
  }

  const highlight = HighlightStyle.define([
    { tag: [t.keyword, t.modifier, t.controlKeyword, t.operatorKeyword], color: "var(--violet)" },
    { tag: [t.string, t.special(t.string), t.regexp], color: "var(--green)" },
    { tag: [t.comment, t.meta], color: "var(--faint)", fontStyle: "italic" },
    { tag: [t.number, t.bool, t.null, t.atom], color: "var(--orange)" },
    { tag: [t.function(t.variableName), t.function(t.propertyName)], color: "var(--blue)" },
    { tag: [t.typeName, t.className, t.namespace], color: "var(--teal)" },
    { tag: [t.tagName, t.heading], color: "var(--pink)", fontWeight: "600" },
    { tag: [t.attributeName, t.propertyName], color: "var(--blue)" },
    { tag: t.link, textDecoration: "underline" },
  ]);

  const theme = EditorView.theme({
    "&": { height: "100%", color: "var(--text)", backgroundColor: "var(--window)", fontSize: "12.5px" },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": { fontFamily: 'ui-monospace, "SF Mono", Menlo, monospace', lineHeight: "20px" },
    ".cm-content": { caretColor: "var(--text)" },
    ".cm-cursor": { borderLeftColor: "var(--text)" },
    ".cm-gutters": { backgroundColor: "var(--window)", color: "var(--faint)", border: "none" },
    // translucent: the selection is drawn in a layer behind the text, an opaque line would hide it
    ".cm-activeLine": { backgroundColor: "color-mix(in srgb, var(--card-hover) 50%, transparent)" },
    ".cm-activeLineGutter": { backgroundColor: "var(--card-hover)" },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection": {
      // stronger than --selected (UI rows) and --blue-bg (matches), so it reads on the active line too
      backgroundColor: "color-mix(in srgb, var(--blue) 30%, transparent) !important",
    },
    ".cm-selectionMatch, .cm-searchMatch": { backgroundColor: "var(--blue-bg)" },
    ".cm-panels": { backgroundColor: "var(--sidebar)", color: "var(--text)", borderColor: "var(--border)" },
    ".cm-marks .cm-gutterElement": { width: "3px", padding: "0", marginRight: "6px" },
    ".cm-mark-modified, .cm-mark-added": { height: "100%" },
    ".cm-mark-modified": { backgroundColor: "var(--blue)" },
    ".cm-mark-added": { backgroundColor: "var(--green)" },
    ".cm-mark-deleted": { height: "4px", width: "6px", backgroundColor: "var(--red)", borderRadius: "0 2px 2px 0" },
  });

  const lang = new Compartment();
  const gut = new Compartment();
  const save = Prec.highest(keymap.of([{ key: "Mod-s", preventDefault: true, run: () => (onSave(), true) }]));
  const changes = EditorView.updateListener.of((u) => {
    // sliceDoc joins lines with the state's lineSeparator, so CRLF files stay CRLF
    if (u.docChanged) onChange(u.state.sliceDoc());
  });

  let el: HTMLDivElement;
  let view: EditorView | undefined;
  let shown: string | null = null;
  /** Kept per path so undo history survives tab switches; dropped when the panel unmounts. */
  const states = new Map<string, EditorState>();

  function make(p: string, txt: string): EditorState {
    const st = EditorState.create({
      doc: txt,
      extensions: [
        basicSetup,
        EditorState.lineSeparator.of(separator),
        syntaxHighlighting(highlight),
        theme,
        save,
        changes,
        lang.of([]),
        gut.of(marksGutter(marks)),
      ],
    });
    void LanguageDescription.matchFilename(languages, p)
      ?.load()
      .then((support) => {
        // by path, not by state identity: the marks effect replaces the state right after open
        const effects = lang.reconfigure(support);
        if (shown === p && view) view.dispatch({ effects });
        else {
          const kept = states.get(p);
          if (kept) states.set(p, kept.update({ effects }).state);
        }
      });
    return st;
  }

  onMount(() => {
    view = new EditorView({ parent: el });
    return () => view?.destroy();
  });

  $effect(() => {
    const p = path;
    const txt = text;
    if (!view || txt === null) return;
    if (shown !== p) {
      if (shown !== null) states.set(shown, view.state);
      const kept = states.get(p);
      view.setState(kept && kept.sliceDoc() === txt ? kept : make(p, txt));
      shown = p;
    } else if (view.state.sliceDoc() !== txt) {
      // reloaded or replaced from outside: a fresh state, history included
      view.setState(make(p, txt));
    }
    states.set(p, view.state);
  });

  $effect(() => {
    const m = marks;
    view?.dispatch({ effects: gut.reconfigure(marksGutter(m)) });
  });
</script>

<div class="code-editor selectable" bind:this={el}></div>

<style>
  .code-editor {
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .code-editor :global(.cm-editor) {
    height: 100%;
  }
</style>
