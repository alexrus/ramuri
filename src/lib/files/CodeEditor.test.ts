// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/svelte";
import { EditorView } from "@codemirror/view";
import CodeEditor from "./CodeEditor.svelte";

afterEach(cleanup);

const mount = (text: string, path = "a.txt") => {
  const onChange = vi.fn();
  const onSave = vi.fn();
  const r = render(CodeEditor, { text, path, marks: [], onChange, onSave });
  const view = EditorView.findFromDOM(r.container.querySelector(".cm-editor") as HTMLElement)!;
  return { ...r, view, onChange, onSave };
};

describe("CodeEditor", () => {
  it("keeps CRLF line endings when a line is edited", () => {
    const { view, onChange } = mount("a\r\nb\r\n");
    view.dispatch({ changes: { from: 1, insert: "x" } });
    expect(onChange).toHaveBeenLastCalledWith("ax\r\nb\r\n");
  });

  it("calls onSave on Mod-S", () => {
    const { view, onSave } = mount("a\n");
    const mac = /Mac/.test(navigator.platform);
    fireEvent.keyDown(view.contentDOM, { key: "s", metaKey: mac, ctrlKey: !mac });
    expect(onSave).toHaveBeenCalledTimes(1);
  });

  it("shows gutter bars from marks", () => {
    const r = render(CodeEditor, {
      text: "a\nb\nc\n",
      path: "a.txt",
      marks: [{ kind: "modified", start: 2, count: 1 }],
      onChange: () => {},
      onSave: () => {},
    });
    expect(r.container.querySelectorAll(".cm-mark-modified")).toHaveLength(1);
  });
});
