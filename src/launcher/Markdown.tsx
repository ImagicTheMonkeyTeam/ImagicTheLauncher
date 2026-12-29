import { For, Match, Switch } from 'solid-js';
import { open } from '@/lib/api';

type Span = { kind: 'text' | 'bold' | 'italic' | 'code'; text: string } | { kind: 'link'; text: string; href: string };

type Block =
    | { kind: 'heading'; level: number; text: string }
    | { kind: 'paragraph'; text: string }
    | { kind: 'quote'; text: string }
    | { kind: 'list'; ordered: boolean; items: string[] }
    | { kind: 'code'; text: string };

const INLINE =
    /(`[^`]+`)|(\*\*[^*]+\*\*|__[^_]+__)|(\*[^*\s][^*]*\*|_[^_\s][^_]*_)|(!?\[[^\]]*\]\([^)\s]+\))|(https:\/\/[^\s<>()]+[^\s<>().,;:!?])/g;

export function spans(text: string): Span[] {
    const out: Span[] = [];
    let last = 0;
    for (const m of text.matchAll(INLINE)) {
        if (m.index > last) out.push({ kind: 'text', text: text.slice(last, m.index) });
        const [all, code, bold, italic, link] = m;
        if (code) out.push({ kind: 'code', text: all.slice(1, -1) });
        else if (bold) out.push({ kind: 'bold', text: all.slice(2, -2) });
        else if (italic) out.push({ kind: 'italic', text: all.slice(1, -1) });
        else if (link) {
            const parts = all.match(/^!?\[([^\]]*)\]\(([^)\s]+)\)$/) ?? [];
            const href = parts[2] ?? '';
            const label = parts[1] || href;
            out.push(href.startsWith('https://') ? { kind: 'link', text: label, href } : { kind: 'text', text: label });
        } else out.push({ kind: 'link', text: all, href: all });
        last = m.index + all.length;
    }
    if (last < text.length) out.push({ kind: 'text', text: text.slice(last) });
    return out;
}

export function blocks(source: string): Block[] {
    const text = source
        .replace(/\r\n?/g, '\n')
        .replace(/<!--[\s\S]*?-->/g, '')
        .replace(/<\/?[a-zA-Z][^>]*>/g, '');
    const out: Block[] = [];
    let paragraph: string[] = [];
    let code: string[] | null = null;
    const flush = () => {
        if (paragraph.length) out.push({ kind: 'paragraph', text: paragraph.join(' ') });
        paragraph = [];
    };
    for (const raw of text.split('\n')) {
        const line = raw.trimEnd();
        if (code) {
            if (/^\s*```/.test(line)) {
                out.push({ kind: 'code', text: code.join('\n') });
                code = null;
            } else code.push(raw);
            continue;
        }
        if (/^\s*```/.test(line)) {
            flush();
            code = [];
            continue;
        }
        const heading = line.match(/^\s*(#{1,6})\s+(.*?)\s*#*$/);
        const item = line.match(/^\s*(?:([-*+])|(\d+)[.)])\s+(.*)$/);
        const quote = line.match(/^\s*>\s?(.*)$/);
        if (!line.trim() || /^\s*([-*_])(\s*\1){2,}\s*$/.test(line)) flush();
        else if (heading) {
            flush();
            out.push({ kind: 'heading', level: heading[1].length, text: heading[2] });
        } else if (item) {
            flush();
            const ordered = !item[1];
            const prev = out[out.length - 1];
            if (prev?.kind === 'list' && prev.ordered === ordered) prev.items.push(item[3]);
            else out.push({ kind: 'list', ordered, items: [item[3]] });
        } else if (quote) {
            flush();
            out.push({ kind: 'quote', text: quote[1] });
        } else paragraph.push(line.trim());
    }
    if (code) out.push({ kind: 'code', text: code.join('\n') });
    flush();
    return out;
}

const is = <K extends Block['kind']>(block: Block, kind: K) =>
    block.kind === kind ? (block as Extract<Block, { kind: K }>) : undefined;

export function Inline(props: { text: string }) {
    return (
        <For each={spans(props.text)}>
            {(span) => (
                <Switch fallback={span.text}>
                    <Match when={span.kind === 'bold'}>
                        <strong class="font-semibold text-ink">{span.text}</strong>
                    </Match>
                    <Match when={span.kind === 'italic'}>
                        <em>{span.text}</em>
                    </Match>
                    <Match when={span.kind === 'code'}>
                        <code class="rounded bg-lift px-1 font-mono text-[0.9em] text-ink">{span.text}</code>
                    </Match>
                    <Match when={span.kind === 'link' && (span as Extract<Span, { kind: 'link' }>)}>
                        {(link) => (
                            <button
                                type="button"
                                class="link break-all"
                                title={link().href}
                                onClick={() => open(link().href)}
                            >
                                {link().text}
                            </button>
                        )}
                    </Match>
                </Switch>
            )}
        </For>
    );
}

export function Markdown(props: { text: string; class?: string }) {
    return (
        <div class={`flex flex-col gap-2.5 text-sm leading-relaxed text-soft select-text ${props.class ?? ''}`}>
            <For each={blocks(props.text)}>
                {(block) => (
                    <Switch>
                        <Match when={is(block, 'heading')}>
                            {(b) => (
                                <p
                                    class="pt-1 heading"
                                    classList={{ 'text-base': b().level <= 2, 'text-sm': b().level > 2 }}
                                >
                                    <Inline text={b().text} />
                                </p>
                            )}
                        </Match>
                        <Match when={is(block, 'list')}>
                            {(b) => (
                                <ul
                                    class="flex flex-col gap-1 pl-5"
                                    classList={{ 'list-decimal': b().ordered, 'list-disc': !b().ordered }}
                                >
                                    <For each={b().items}>
                                        {(item) => (
                                            <li>
                                                <Inline text={item} />
                                            </li>
                                        )}
                                    </For>
                                </ul>
                            )}
                        </Match>
                        <Match when={is(block, 'code')}>
                            {(b) => (
                                <pre class="overflow-x-auto well rounded-field p-3 font-mono text-xs text-ink">
                                    {b().text}
                                </pre>
                            )}
                        </Match>
                        <Match when={is(block, 'quote')}>
                            {(b) => (
                                <p class="border-l-2 border-line pl-3">
                                    <Inline text={b().text} />
                                </p>
                            )}
                        </Match>
                        <Match when={is(block, 'paragraph')}>
                            {(b) => (
                                <p>
                                    <Inline text={b().text} />
                                </p>
                            )}
                        </Match>
                    </Switch>
                )}
            </For>
        </div>
    );
}
