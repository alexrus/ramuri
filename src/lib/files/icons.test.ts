import { describe, expect, it, vi } from "vitest";
import { fileIcon, folderIcon } from "./icons";

const gen = vi.hoisted(() => ({ calls: 0 }));
vi.mock("material-icon-theme", async (orig) => {
  const a = await orig<typeof import("material-icon-theme")>();
  return { ...a, generateManifest: (...x: Parameters<typeof a.generateManifest>) => (gen.calls++, a.generateManifest(...x)) };
});

it("builds the manifest on first use, not on import", () => {
  expect(gen.calls).toBe(0);
  fileIcon("a.ts");
  folderIcon("src", false);
  expect(gen.calls).toBe(1);
});

const svg = (u: string | null) => (u ?? "").slice((u ?? "").lastIndexOf("/") + 1).replace(/\?.*$/, "");

describe("fileIcon", () => {
  it("matches exact file names first", () => expect(svg(fileIcon("package.json").dark)).toBe("nodejs.svg"));
  it("is case-insensitive", () => expect(svg(fileIcon("README.MD").dark)).toBe("readme.svg"));
  it("matches mixed-case manifest names in any case", () => {
    expect(svg(fileIcon("PKGBUILD").dark)).not.toBe("file.svg");
    expect(fileIcon("Pkgbuild").dark).toBe(fileIcon("PKGBUILD").dark);
    expect(fileIcon("cmakepresets.json").dark).toBe(fileIcon("CMakePresets.json").dark);
  });
  it("prefers the longest extension", () => expect(svg(fileIcon("a.test.ts").dark)).toBe("test-ts.svg"));
  it("maps plain extensions", () => {
    expect(svg(fileIcon("a.ts").dark)).toBe("typescript.svg");
    expect(svg(fileIcon("main.rs").dark)).toBe("rust.svg");
  });
  it("matches extensionless names", () => expect(svg(fileIcon("Dockerfile").dark)).toBe("docker.svg"));
  it("defaults unknown files", () => {
    expect(svg(fileIcon("x.zzz").dark)).toBe("file.svg");
    expect(svg(fileIcon("noext").dark)).toBe("file.svg");
  });
  it("has no light variant when none differs", () => expect(fileIcon("a.ts").light).toBeNull());
  it("has a light variant where the manifest overrides it", () => {
    expect(svg(fileIcon("Cargo.toml").dark)).not.toBe("");
    expect(svg(fileIcon("a.toml").light)).toBe("toml_light.svg");
  });
  it("takes the light variant from the level the dark icon matched on", () => {
    // dark matches the file name; the light .toml extension override must not leak in
    expect(svg(fileIcon("pyproject.toml").dark)).not.toBe("toml.svg");
    expect(fileIcon("pyproject.toml").light).toBeNull();
  });
  it("returns the same object for repeated names", () => expect(fileIcon("a.ts")).toBe(fileIcon("a.ts")));
});

describe("folderIcon", () => {
  it("resolves named folders, closed and open", () => {
    expect(svg(folderIcon("src", false).dark)).toBe("folder-src.svg");
    expect(svg(folderIcon("SRC", true).dark)).toBe("folder-src-open.svg");
  });
  it("matches mixed-case manifest folders in any case", () => {
    expect(svg(folderIcon("META-INF", false).dark)).not.toBe("folder.svg");
    expect(folderIcon("meta-inf", true).dark).toBe(folderIcon("META-INF", true).dark);
  });
  it("defaults unknown folders", () => {
    expect(svg(folderIcon("zzz", false).dark)).toBe("folder.svg");
    expect(svg(folderIcon("zzz", true).dark)).toBe("folder-open.svg");
  });
});
