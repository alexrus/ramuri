<script lang="ts">
  import { onMount } from "svelte";
  import type { FileDiff } from "../generated/FileDiff";
  import VirtualList from "./VirtualList.svelte";
  import { lineWrap } from "../stores/lineWrap.svelte";
  import { flattenDiff, largeLabel, specialState } from "./rows";
  import {
    ensureLang,
    highlightHunk,
    langFromPath,
    loadHighlighter,
    type Highlighter,
    type Token,
  } from "./highlight";

  const ROW_HEIGHT = 20;

  let {
    diff,
    loading,
    onShowFull,
    highlighter = loadHighlighter,
  }: {
    diff: FileDiff | null;
    loading: boolean;
    onShowFull: () => void;
    highlighter?: () => Promise<Highlighter>;
  } = $props();

  function readDark(): boolean {
    const root = document.documentElement;
    const t = root.getAttribute("data-theme");
    if (t) return t === "dark";
    return typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: dark)").matches;
  }
  let dark = $state(readDark());

  onMount(() => {
    const update = () => (dark = readDark());
    const mo = new MutationObserver(update);
    mo.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const mq = typeof matchMedia === "function" ? matchMedia("(prefers-color-scheme: dark)") : null;
    mq?.addEventListener?.("change", update);
    return () => {
      mo.disconnect();
      mq?.removeEventListener?.("change", update);
    };
  });

  const wrap = $derived(lineWrap.value);
  const rows = $derived(diff && !diff.tooLarge ? flattenDiff(diff) : []);
  const special = $derived(diff ? specialState(diff) : null);
  // File identity: a refresh of the same file keeps the scroll position, a new file resets it.
  const fileKey = $derived(diff ? `${diff.oldPath ?? ""}\0${diff.newPath ?? ""}` : "");
  const lang = $derived(diff ? langFromPath(diff.newPath ?? diff.oldPath ?? "") : null);

  // Highlighter + grammar become ready asynchronously; rows stay plain until then.
  let hl: Highlighter | null = $state(null);
  $effect(() => {
    const l = lang;
    hl = null;
    if (!l || rows.length === 0) return;
    let cancelled = false;
    (async () => {
      try {
        const h = await highlighter();
        await ensureLang(h, l);
        if (!cancelled) hl = h;
      } catch {
        // Stay plain.
      }
    })();
    return () => (cancelled = true);
  });

  // Tokens are computed per hunk, only when one of its rows is rendered, then memoized.
  const cache = $derived.by(() => {
    void [hl, dark, rows, lang];
    return new Map<number, Map<number, Token[]>>();
  });

  function tokensFor(i: number): Token[] | null {
    if (!hl || !lang) return null;
    const row = rows[i];
    if (row.kind === "hunk" || row.kind === "noNewline") return null;
    let byRow = cache.get(row.hunk);
    if (!byRow) {
      byRow = new Map();
      const idx: number[] = [];
      const texts: string[] = [];
      let first = i;
      while (first > 0 && rows[first - 1].hunk === row.hunk) first--;
      for (let j = first; j < rows.length && rows[j].hunk === row.hunk; j++) {
        const r = rows[j];
        if (r.kind === "hunk" || r.kind === "noNewline") continue;
        idx.push(j);
        texts.push(r.text.replace(/\r$/, ""));
      }
      try {
        const toks = highlightHunk(hl, texts, lang, dark);
        idx.forEach((j, k) => byRow!.set(j, toks[k] ?? []));
      } catch {
        // Plain on failure.
      }
      cache.set(row.hunk, byRow);
    }
    return byRow.get(i) ?? null;
  }

  const mark = { add: "+", del: "−", context: " ", noNewline: " " } as const;
</script>

<div class="diff selectable" class:wrap>
  {#if loading && !diff}
    <div class="skeleton" data-skeleton>
      {#each Array(12) as _, i}
        <div class="bar" style:width="{40 + ((i * 37) % 50)}%"></div>
      {/each}
    </div>
  {:else if !diff}
    <div class="note"></div>
  {:else if diff.tooLarge}
    <div class="note">
      <span>{largeLabel(diff)}</span>
      <button type="button" onclick={onShowFull}>Show diff</button>
    </div>
  {:else if special}
    <div class="note">{special}</div>
  {:else}
    {#key fileKey}
    <VirtualList count={rows.length} rowHeight={ROW_HEIGHT} measured={wrap}>
      {#snippet row(i)}
        {@const r = rows[i]}
        {#if r.kind === "hunk"}
          <div class="dl hunk" data-row={i}>
            <span class="ln"></span><span class="ln"></span><span class="c">{r.header}</span>
          </div>
        {:else}
          {@const toks = tokensFor(i)}
          <div class="dl {r.kind}" data-row={i}>
            <span class="ln">{r.oldNo ?? ""}</span><span class="ln">{r.newNo ?? ""}</span>
            <span class="c"><span class="mk">{mark[r.kind]}</span><span class="code"
                >{#if toks}{#each toks as t}<span data-tok style:color={t.color}>{t.content}</span
                    >{/each}{:else}{r.text.replace(/\r$/, "")}{/if}{r.truncated ? "…" : ""}</span
              ></span
            >
          </div>
        {/if}
      {/snippet}
    </VirtualList>
    {/key}
  {/if}
</div>

<style>
  .diff {
    height: 100%;
    min-height: 0;
    font-family: "SF Mono", ui-monospace, Menlo, monospace;
    font-size: 12px;
  }
  .dl {
    display: grid;
    grid-template-columns: 44px 44px 1fr;
    white-space: pre;
    line-height: 20px;
    height: 20px;
  }
  .wrap .dl {
    grid-template-columns: 44px 44px minmax(0, 1fr);
    height: auto;
    align-items: start;
  }
  /* Only the code wraps; line numbers stay on one line. */
  .wrap .dl .c {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .ln {
    color: var(--faint);
    text-align: right;
    padding-right: 10px;
    -webkit-user-select: none;
    user-select: none;
  }
  .hunk {
    background: var(--diff-hunk);
    color: var(--muted);
  }
  .add {
    background: var(--diff-add);
  }
  .del {
    background: var(--diff-del);
  }
  .mk {
    display: inline-block;
    width: 16px;
    -webkit-user-select: none;
    user-select: none;
  }
  .add .mk {
    color: var(--green);
  }
  .del .mk {
    color: var(--red);
  }
  .note {
    padding: 24px 16px;
    color: var(--muted);
    font-family: -apple-system, BlinkMacSystemFont, sans-serif;
    display: flex;
    gap: 12px;
    align-items: center;
  }
  .skeleton {
    padding: 12px 16px;
    display: grid;
    gap: 8px;
  }
  .bar {
    height: 12px;
    border-radius: 3px;
    background: var(--diff-hunk);
  }
</style>
