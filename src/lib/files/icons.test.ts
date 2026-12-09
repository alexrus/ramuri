import { describe, expect, it } from "vitest";
import { fileIcon, folderIcon } from "./icons";

describe("fileIcon", () => {
  it.each([
    ["index.ts", "file-code"],
    ["App.svelte", "file-code"],
    ["main.rs", "file-code"],
    ["styles.css", "file-code"],
    ["app.test.ts", "file-check"],
    ["totals.spec.js", "file-check"],
    ["tsconfig.json", "file-json"],
    ["package.json", "file-json"],
    ["Cargo.toml", "file-cog"],
    ["ci.yml", "file-cog"],
    [".gitignore", "file-cog"],
    [".env", "file-cog"],
    ["run.sh", "file-terminal"],
    ["Dockerfile", "file-terminal"],
    ["Makefile", "file-terminal"],
    ["README.md", "file-text"],
    ["README", "file-text"],
    ["notes.txt", "file-text"],
    ["LICENSE", "file-badge"],
    ["logo.png", "file-image"],
    ["icon.svg", "file-image"],
    ["notes.xyz", "file"],
    ["noext", "file"],
  ])("%s -> %s", (name, icon) => expect(fileIcon(name)).toBe(icon));

  it("ignores case", () => {
    expect(fileIcon("LOGO.PNG")).toBe("file-image");
    expect(fileIcon("dockerfile")).toBe("file-terminal");
    expect(fileIcon("License")).toBe("file-badge");
  });
});

describe("folderIcon", () => {
  it("is closed or open", () => {
    expect(folderIcon(false)).toBe("folder");
    expect(folderIcon(true)).toBe("folder-open");
  });
});
