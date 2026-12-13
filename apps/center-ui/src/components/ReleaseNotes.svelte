<script lang="ts">
  interface InlineSpan {
    kind: 'text' | 'bold' | 'code';
    text: string;
  }

  type NoteBlock =
    | { kind: 'heading'; level: number; spans: InlineSpan[] }
    | { kind: 'list'; ordered: boolean; items: InlineSpan[][] }
    | { kind: 'paragraph'; spans: InlineSpan[] };

  let { notes }: { notes: string } = $props();

  function parseInline(raw: string): InlineSpan[] {
    const cleaned = raw.replace(/\[([^\]]+)\]\((https?:\/\/[^)\s]+)\)/g, '$1');
    const spans: InlineSpan[] = [];
    const tokenRe = /`([^`]+)`|\*\*([^*]+)\*\*|__([^_]+)__/g;
    let last = 0;
    let match: RegExpExecArray | null;

    while ((match = tokenRe.exec(cleaned)) !== null) {
      if (match.index > last) {
        spans.push({ kind: 'text', text: cleaned.slice(last, match.index) });
      }
      if (match[1] !== undefined) {
        spans.push({ kind: 'code', text: match[1] });
      } else {
        spans.push({ kind: 'bold', text: match[2] ?? match[3] ?? '' });
      }
      last = tokenRe.lastIndex;
    }

    if (last < cleaned.length) {
      spans.push({ kind: 'text', text: cleaned.slice(last) });
    }
    return spans.length > 0 ? spans : [{ kind: 'text', text: cleaned }];
  }

  function parseBlocks(raw: string): NoteBlock[] {
    const lines = raw.replace(/\r\n/g, '\n').split('\n');
    const blocks: NoteBlock[] = [];
    let listItems: InlineSpan[][] = [];
    let listOrdered = false;
    let paraLines: string[] = [];

    const flushPara = () => {
      if (paraLines.length === 0) return;
      blocks.push({ kind: 'paragraph', spans: parseInline(paraLines.join(' ')) });
      paraLines = [];
    };

    const flushList = () => {
      if (listItems.length === 0) return;
      blocks.push({ kind: 'list', ordered: listOrdered, items: listItems });
      listItems = [];
    };

    for (const rawLine of lines) {
      const line = rawLine.trim();
      if (!line || /^[-*_]{3,}$/.test(line)) {
        flushPara();
        flushList();
        continue;
      }

      const heading = /^(#{1,4})\s+(.+)$/.exec(line);
      if (heading) {
        flushPara();
        flushList();
        blocks.push({
          kind: 'heading',
          level: heading[1].length,
          spans: parseInline(heading[2].replace(/\s+#+$/, '')),
        });
        continue;
      }

      const bullet = /^(?:[-*•])\s+(.+)$/.exec(line);
      if (bullet) {
        flushPara();
        if (listItems.length > 0 && listOrdered) flushList();
        listOrdered = false;
        listItems.push(parseInline(bullet[1]));
        continue;
      }

      const numbered = /^\d+[.)]\s+(.+)$/.exec(line);
      if (numbered) {
        flushPara();
        if (listItems.length > 0 && !listOrdered) flushList();
        listOrdered = true;
        listItems.push(parseInline(numbered[1]));
        continue;
      }

      flushList();
      paraLines.push(line);
    }

    flushPara();
    flushList();
    return blocks;
  }

  let blocks = $derived(parseBlocks(notes));
</script>

{#snippet renderSpans(spans: InlineSpan[])}
  {#each spans as span}
    {#if span.kind === 'code'}
      <code class="rn-code mono"><bdi>{span.text}</bdi></code>
    {:else if span.kind === 'bold'}
      <strong class="rn-bold">{span.text}</strong>
    {:else}
      {span.text}
    {/if}
  {/each}
{/snippet}

{#if blocks.length > 0}
  <div class="release-notes-box scroll-y" dir="auto">
    {#each blocks as block}
      {#if block.kind === 'heading'}
        <h4 class="rn-heading" class:rn-h1={block.level <= 2}>
          {@render renderSpans(block.spans)}
        </h4>
      {:else if block.kind === 'list'}
        {#if block.ordered}
          <ol class="rn-list rn-olist">
            {#each block.items as item}
              <li>{@render renderSpans(item)}</li>
            {/each}
          </ol>
        {:else}
          <ul class="rn-list">
            {#each block.items as item}
              <li>{@render renderSpans(item)}</li>
            {/each}
          </ul>
        {/if}
      {:else}
        <p class="rn-para">{@render renderSpans(block.spans)}</p>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .release-notes-box {
    margin-top: 10px;
    padding: 12px 14px;
    border-radius: var(--radius-md);
    background: var(--surface-subtle, rgba(255, 255, 255, 0.025));
    border: 1px solid var(--hairline);
    max-height: 210px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    font-size: var(--text-xs);
    line-height: 1.58;
    color: var(--text-secondary);
  }

  :root[data-theme='light'] .release-notes-box {
    background: rgba(15, 23, 42, 0.025);
  }

  .rn-heading {
    margin: 2px 0 0;
    font-size: 12.5px;
    font-weight: 620;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .rn-heading.rn-h1 {
    font-size: 13px;
  }

  .rn-para {
    margin: 0;
  }

  .rn-list {
    margin: 0;
    padding-inline-start: 18px;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .rn-list li::marker {
    color: var(--text-muted);
  }

  .rn-bold {
    color: var(--text-primary);
    font-weight: 600;
  }

  .rn-code {
    display: inline-block;
    padding: 1px 5px;
    border-radius: 5px;
    font-size: 11px;
    line-height: 1.4;
    background: var(--surface-interactive);
    border: 1px solid var(--hairline);
    color: var(--text-primary);
    vertical-align: baseline;
  }
</style>
