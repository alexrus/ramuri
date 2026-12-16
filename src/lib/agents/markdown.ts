/** A small Markdown subset for the agent's message. No HTML, no links, no images: anything else stays text. */
export type Inline = { text: string; bold?: true; code?: true };
export type Block =
  | { kind: "p"; inline: Inline[] }
  | { kind: "h"; inline: Inline[] }
  | { kind: "ul" | "ol"; start: number; items: Inline[][] }
  | { kind: "code"; text: string };

const FENCE = /^\s*```/;
const HEADING = /^#{1,6}\s+(.*)$/;
const ITEM = /^\s*([-*]|\d+\.)\s+(.*)$/;

function inline(src: string, bold = false): Inline[] {
  const out: Inline[] = [];
  let plain = "";
  const flush = () => {
    if (plain) out.push(bold ? { text: plain, bold: true } : { text: plain });
    plain = "";
  };
  let i = 0;
  while (i < src.length) {
    if (src[i] === "`") {
      const end = src.indexOf("`", i + 1);
      if (end > i + 1) {
        flush();
        const code = src.slice(i + 1, end);
        out.push(bold ? { text: code, bold: true, code: true } : { text: code, code: true });
        i = end + 1;
        continue;
      }
    }
    if (!bold && src.startsWith("**", i)) {
      const end = src.indexOf("**", i + 2);
      const inner = end > 0 ? src.slice(i + 2, end) : "";
      // "2 ** 3" is arithmetic, not bold: the marks must hug their text.
      if (inner && inner.trim() === inner) {
        flush();
        out.push(...inline(inner, true));
        i = end + 2;
        continue;
      }
    }
    plain += src[i++];
  }
  flush();
  return out;
}

export function parseMarkdown(src: string): Block[] {
  const lines = src.split("\n");
  const blocks: Block[] = [];
  const startsBlock = (l: string) => FENCE.test(l) || HEADING.test(l) || ITEM.test(l);
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (!line.trim()) {
      i++;
    } else if (FENCE.test(line)) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !FENCE.test(lines[i])) body.push(lines[i++]);
      i++; // closing fence; an unclosed one runs to the end
      blocks.push({ kind: "code", text: body.join("\n") });
    } else if (HEADING.test(line)) {
      blocks.push({ kind: "h", inline: inline(line.match(HEADING)![1].trim()) });
      i++;
    } else if (ITEM.test(line)) {
      const first = line.match(ITEM)![1];
      const kind = first.endsWith(".") ? "ol" : "ul";
      const items: string[] = [];
      while (i < lines.length && lines[i].trim()) {
        const m = lines[i].match(ITEM);
        if (m) {
          if ((m[1].endsWith(".") ? "ol" : "ul") !== kind) break;
          items.push(m[2].trim());
        } else if (FENCE.test(lines[i]) || HEADING.test(lines[i])) {
          break;
        } else {
          items[items.length - 1] += `\n${lines[i].trim()}`;
        }
        i++;
      }
      blocks.push({
        kind,
        start: kind === "ol" ? parseInt(first, 10) : 1,
        items: items.map((t) => inline(t)),
      });
    } else {
      const para: string[] = [];
      while (i < lines.length && lines[i].trim() && (para.length === 0 || !startsBlock(lines[i]))) {
        para.push(lines[i++].trim());
      }
      blocks.push({ kind: "p", inline: inline(para.join("\n")) });
    }
  }
  return blocks;
}
