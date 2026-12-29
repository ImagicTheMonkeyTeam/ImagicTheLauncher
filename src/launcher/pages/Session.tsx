import { createEffect, createResource, createSignal, For, on, onCleanup, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import alert from '@/icons/circle-alert.svg?raw';
import clockIcon from '@/icons/clock-01.svg?raw';
import file from '@/icons/file-search.svg?raw';
import { Since } from '@/launcher/pages/Since';
import {
    copyText,
    lastExit,
    packing,
    packLogs,
    playing,
    sessionEnded,
    sessionText,
    setLastExit
} from '@/launcher/store';
import type { LogChunk, SessionHistory } from '@/launcher/types';
import { call, settled } from '@/lib/api';
import { decimal, duration } from '@/lib/format';

const started = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString('pt-BR', {
        day: '2-digit',
        month: '2-digit',
        hour: '2-digit',
        minute: '2-digit'
    });

/** Play time, crashes and average FPS of this port, by version, from the sessions the launcher opened. */
export function Sessions(props: { id: string }) {
    const [history, { refetch }] = createResource(
        () => props.id,
        (id) => call<SessionHistory>('sessions_view', { id })
    );
    createEffect(on(sessionEnded, () => refetch(), { defer: true }));

    return (
        <Show when={settled(history)?.recent.length ? settled(history) : undefined}>
            {(h) => (
                <>
                    <SectionTitle icon={clockIcon}>Sessões · {duration(h().seconds)} no total</SectionTitle>
                    <div class="flex flex-col gap-1.5">
                        <For each={h().versions}>
                            {(v) => (
                                <div class="flex h-10 shrink-0 items-center gap-4 rounded-field px-4 text-sm panel tabular-nums">
                                    <b class="w-28 truncate text-strong">{v.tag}</b>
                                    <span class="flex-1 text-soft">
                                        {v.sessions} {v.sessions === 1 ? 'sessão' : 'sessões'} · {duration(v.seconds)}
                                    </span>
                                    <span class={v.crashes ? 'text-bad' : 'text-soft'}>
                                        {v.crashes} {v.crashes === 1 ? 'queda' : 'quedas'}
                                    </span>
                                    <span class="w-24 text-right text-soft">
                                        {v.fpsAvg == null ? 'FPS —' : `FPS ${decimal(v.fpsAvg, 0)}`}
                                    </span>
                                </div>
                            )}
                        </For>
                    </div>
                    <ul class="flex flex-col gap-1 text-xs text-soft">
                        <For each={h().recent.slice(0, 5)}>
                            {(s) => (
                                <li class="flex gap-3 tabular-nums">
                                    <span class="w-24">{started(s.start)}</span>
                                    <span class="w-20 truncate">{s.tag}</span>
                                    <span class={s.crashed ? 'text-bad' : ''}>{sessionText(s)}</span>
                                </li>
                            )}
                        </For>
                    </ul>
                    <Note>
                        FPS médio só quando o port escreve a linha de FPS no log (família larp). O 1% mínimo não
                        aparece: o log traz médias de 200 quadros, não cada quadro. Nada é injetado no jogo.
                    </Note>
                </>
            )}
        </Show>
    );
}

/** The last crash of this port, explained only when the cause is known. */
export function LastExit(props: { id: string }) {
    return (
        <Show when={lastExit()?.id === props.id && lastExit()}>
            {(exit) => (
                <div class="flex shrink-0 flex-wrap items-start gap-3 rounded-card bg-bad/10 p-4 text-sm border border-bad/35">
                    <Glyph svg={alert} class="mt-0.5 size-5 shrink-0 text-bad" />
                    <div class="flex min-w-[16rem] flex-1 flex-col gap-1">
                        <b class="text-bad">Fechou com erro{exit().code ? ` (código ${exit().code})` : ''}</b>
                        <Show
                            when={exit().advice}
                            fallback={
                                <span class="text-soft">
                                    Não reconhecemos esta falha, então não damos palpite. Empacote os logs e mande para
                                    quem for ajudar.
                                </span>
                            }
                        >
                            {(a) => (
                                <>
                                    <span>{a().problem}</span>
                                    <span class="text-soft">O que fazer: {a().action}</span>
                                </>
                            )}
                        </Show>
                    </div>
                    <Button kind="outline" disabled={packing()} onClick={packLogs}>
                        {packing() ? 'Empacotando…' : 'Empacotar logs'}
                    </Button>
                    <Button kind="outline" onClick={() => setLastExit(null)}>
                        Dispensar
                    </Button>
                    <Since id={props.id} />
                </div>
            )}
        </Show>
    );
}

/** The port's own output, updated every second while it runs. */
export function PortLog(props: { id: string }) {
    const [text, setText] = createSignal('');
    let next: number | null = null;
    let box: HTMLPreElement | undefined;
    const readOnce = async (id: string) => {
        const chunk = await call<LogChunk>('port_log', { id, from: next }).catch(() => null);
        if (!chunk) return;
        const restarted = next !== null && chunk.next < next;
        next = chunk.next;
        if (!chunk.text && !restarted) return;
        // Follow the end only if the person is already there; scrolled up to read, the view stays put.
        const atEnd = !box || box.scrollHeight - box.scrollTop - box.clientHeight < 8;
        setText((t) => (restarted ? chunk.text : t + chunk.text).split('\n').slice(-300).join('\n'));
        if (box && atEnd) box.scrollTop = box.scrollHeight;
    };
    // One read at a time (a slow read would duplicate text) and at most one waiting behind it.
    let chain = Promise.resolve();
    let queued = false;
    const read = (id: string) => {
        if (queued) return;
        queued = true;
        chain = chain.then(() => {
            queued = false;
            return readOnce(id);
        });
    };
    read(props.id);
    createEffect(() => {
        // The id is read here, never inside the cleanup: there the page may already be gone.
        const id = props.id;
        if (playing() !== id) return;
        const timer = setInterval(() => read(id), 1000);
        onCleanup(() => {
            clearInterval(timer);
            read(id);
        });
    });

    return (
        <>
            <SectionTitle
                icon={file}
                actions={
                    <div class="flex gap-2">
                        <Button kind="outline" disabled={!text()} onClick={() => copyText(text(), 'Log copiado.')}>
                            Copiar
                        </Button>
                        <Button kind="outline" disabled={packing()} onClick={packLogs}>
                            {packing() ? 'Empacotando…' : 'Empacotar logs'}
                        </Button>
                    </div>
                }
            >
                {playing() === props.id ? 'Log ao vivo' : 'Log da última partida'}
            </SectionTitle>
            <Show when={text()} fallback={<p class="text-sm text-soft">O port ainda não escreveu nada.</p>}>
                <pre
                    ref={box}
                    class="max-h-56 shrink-0 overflow-y-auto whitespace-pre-wrap well rounded-field p-3 font-mono text-xs text-soft"
                >
                    {text()}
                </pre>
            </Show>
        </>
    );
}
