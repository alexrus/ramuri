import { describe, expect, it } from "vitest";
import { parseFrame, trimFrame } from "./frames";

/** An 8-byte little-endian offset header followed by `bytes`. */
function frame(offset: bigint, bytes: number[]): ArrayBuffer {
  const buf = new ArrayBuffer(8 + bytes.length);
  new DataView(buf).setBigUint64(0, offset, true);
  new Uint8Array(buf, 8).set(bytes);
  return buf;
}

describe("frames", () => {
  it("frame_parse_and_resync", () => {
    const parsed = parseFrame(frame(0x1_0000_0005n, [104, 105]));
    expect(parsed).not.toBe("resync");
    if (parsed === "resync") return;
    expect(parsed.offset).toBe(0x1_0000_0005);
    expect(Array.from(parsed.bytes)).toEqual([104, 105]);

    const empty = parseFrame(frame(7n, []));
    expect(empty).toEqual({ offset: 7, bytes: new Uint8Array(0) });

    expect(parseFrame(frame(0xffff_ffff_ffff_ffffn, []))).toBe("resync");
  });

  it("frame_overlap_trimmed", () => {
    const bytes = Uint8Array.from({ length: 20 }, (_, i) => i);
    const kept = trimFrame(100, 90, bytes);
    expect(kept && Array.from(kept)).toEqual([10, 11, 12, 13, 14, 15, 16, 17, 18, 19]);
    expect(trimFrame(100, 80, new Uint8Array(10))).toBeNull();
    // A frame starting at or after the held end is kept whole.
    expect(trimFrame(100, 100, bytes)).toBe(bytes);
    // An empty frame has nothing new.
    expect(trimFrame(100, 100, new Uint8Array(0))).toBeNull();
  });
});
