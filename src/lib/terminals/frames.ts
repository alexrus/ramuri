/**
 * Terminal output frames as the core sends them over the channel (and as
 * `get_terminal_buffer` returns the buffer): an 8-byte little-endian stream
 * offset, then the bytes. An all-0xFF offset with no bytes is a resync.
 */

export type Frame = { offset: number; bytes: Uint8Array };

const HEADER = 8;
const TWO_32 = 2 ** 32;

export function parseFrame(buf: ArrayBuffer): Frame | "resync" {
  if (buf.byteLength < HEADER) throw new Error(`terminal frame too short: ${buf.byteLength} bytes`);
  const view = new DataView(buf);
  const lo = view.getUint32(0, true);
  const hi = view.getUint32(4, true);
  if (lo === 0xffff_ffff && hi === 0xffff_ffff) return "resync";
  // Offsets stay below 2^53, so a plain number is exact.
  return { offset: hi * TWO_32 + lo, bytes: new Uint8Array(buf, HEADER) };
}

/**
 * The part of a frame after `heldEnd` (the stream offset just past what the
 * terminal already holds); `null` when the frame brings nothing new.
 */
export function trimFrame(heldEnd: number, offset: number, bytes: Uint8Array): Uint8Array | null {
  const end = offset + bytes.length;
  if (end <= heldEnd) return null;
  return offset >= heldEnd ? bytes : bytes.subarray(heldEnd - offset);
}
