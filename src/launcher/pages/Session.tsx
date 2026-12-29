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
    setLastExit,
    shownTag
} from '@/launcher/store';
import type { LogChunk, SessionHistory } from '@/launcher/types';
import { call, settled } from '@/lib/api';
import { decimal, duration } from '@/lib/format';
import { locale, t, tn } from '@/lib/i18n';

const started = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString(locale(), {
        day: '2-digit',
        month: '2-digit',
        hour: '2-digit',
        minute: '2-digit'
    });

const gigabytes = (mb: number) => `${decimal(mb / 1024)} GB`;

/** "4 FPS a mais que na v0.7.5", from the rounded averages the screen shows. */
const against = (now: number, before: number) => Math.round(now) - Math.round(before);

function comparisons(h: SessionHistory) {
    const [last, ...older] = h.recent;
    const fps = last?.fps?.avg;
    if (!last || fps == null) return [];
    const out: string[] = [];
    const previous = older.find((s) => s.tag === last.tag && s.fps)?.fps?.avg;
    if (previous != null) {
        const d = against(fps, previous);
        if (d > 0) out.push(t('{n} FPS a mais que na sessão anterior desta versão.', { n: d }));
        else if (d < 0) out.push(t('{n} FPS a menos que na sessão anterior desta versão.', { n: -d }));
        else out.push(t('Mesmo FPS médio da sessão anterior desta versão.'));
    }
    const others = h.versions.filter((v) => v.tag !== last.tag && v.fpsAvg != null);
    const best = others.sort((a, b) => (b.fpsAvg ?? 0) - (a.fpsAvg ?? 0))[0];
    if (best?.fpsAvg != null) {
        const d = against(fps, best.fpsAvg);
        if (d > 0)
            out.push(t('{n} FPS a mais que na {tag}, a melhor das outras versões.', { n: d, tag: shownTag(best.tag) }));
        else if (d < 0)
            out.push(t('{n} FPS a menos que na {tag}, a sua melhor versão.', { n: -d, tag: shownTag(best.tag) }));
        else out.push(t('Mesmo FPS médio da {tag}, a melhor das outras versões.', { tag: shownTag(best.tag) }));
    }
    return out;
}

function LastSession(props: { history: SessionHistory }) {
    const last = () => props.history.recent[0];
    const numbers = () => {
        const { fps, vramMb, ramMb } = last() ?? {};
        return [
            fps && { label: t('FPS médio'), value: decimal(fps.avg, 0) },
            fps?.low1 != null && { label: t('1% mais baixo (estimativa)'), value: `${decimal(fps.low1, 0)} FPS` },
            fps?.low5 != null && { label: t('5% mais baixo (estimativa)'), value: `${decimal(fps.low5, 0)} FPS` },
            fps?.worstMs != null && { label: t('Pior quadro'), value: `${decimal(fps.worstMs, 0)} ms` },
            vramMb != null && { label: t('Memória de vídeo (pico)'), value: gigabytes(vramMb) },
            ramMb != null && { label: t('RAM do port (pico)'), value: gigabytes(ramMb) }
        ].filter((n) => !!n);
    };

    return (
        <Show when={numbers().length}>
            <SectionTitle icon={clockIcon}>
                {t('Última sessão · {tag}', { tag: shownTag(last()?.tag ?? '') })}
            </SectionTitle>
            <div class="flex shrink-0 flex-col gap-3 rounded-card p-4 text-sm panel">
                <dl class="grid grid-cols-3 gap-3 tabular-nums">
                    <For each={numbers()}>
                        {(n) => (
                            <div class="flex flex-col gap-0.5">
                                <dt class="text-caption text-soft">{n.label}</dt>
                                <dd class="text-base font-semibold text-strong">{n.value}</dd>
                            </div>
                        )}
                    </For>
                </dl>
                <For each={comparisons(props.history)}>{(line) => <p>{line}</p>}</For>
                <Show when={last()?.fps}>
                    <p class="text-xs text-soft">
                        {t(
                            'O FPS conta só os quadros que o jogo desenha: os gerados pela placa (frame generation) ficam de fora. O começo da sessão, de carregamento, não entra. As piores quedas são aproximadas.'
                        )}
                    </p>
                </Show>
            </div>
        </Show>
    );
}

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
                    <LastSession history={h()} />
                    <SectionTitle icon={clockIcon}>
                        {t('Sessões · {time} no total', { time: duration(h().seconds) })}
                    </SectionTitle>
                    <div class="flex flex-col gap-1.5">
                        <For each={h().versions}>
                            {(v) => (
                                <div class="flex h-10 shrink-0 items-center gap-4 rounded-field px-4 text-sm panel tabular-nums">
                                    <b class="w-28 truncate text-strong">{shownTag(v.tag)}</b>
                                    <span class="flex-1 text-soft">
                                        {tn(v.sessions, '1 sessão', '{n} sessões')} · {duration(v.seconds)}
                                    </span>
                                    <span class={v.crashes ? 'text-bad' : 'text-soft'}>
                                        {tn(v.crashes, '1 queda', '{n} quedas')}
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
                                    <span class="w-20 truncate">{shownTag(s.tag)}</span>
                                    <span class={s.crashed ? 'text-bad' : ''}>{sessionText(s)}</span>
                                </li>
                            )}
                        </For>
                    </ul>
                    <Note>
                        {t(
                            'FPS médio só quando o port escreve a linha de FPS no log (família larp). O 1% mínimo não aparece: o log traz médias de 200 quadros, não cada quadro. Nada é injetado no jogo.'
                        )}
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
                        <b class="text-bad">
                            {exit().code
                                ? t('Fechou com erro (código {code})', { code: exit().code ?? '' })
                                : t('Fechou com erro')}
                        </b>
                        <Show
                            when={exit().advice}
                            fallback={
                                <span class="text-soft">
                                    {t(
                                        'Não reconhecemos esta falha, então não damos palpite. Empacote os logs e mande para quem for ajudar.'
                                    )}
                                </span>
                            }
                        >
                            {(a) => (
                                <>
                                    <span>{a().problem}</span>
                                    <span class="text-soft">{t('O que fazer: {action}', { action: a().action })}</span>
                                </>
                            )}
                        </Show>
                    </div>
                    <Button kind="outline" disabled={packing()} onClick={packLogs}>
                        {packing() ? t('Empacotando…') : t('Empacotar logs')}
                    </Button>
                    <Button kind="outline" onClick={() => setLastExit(null)}>
                        {t('Dispensar')}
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
        setText((old) => (restarted ? chunk.text : old + chunk.text).split('\n').slice(-300).join('\n'));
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
                        <Button kind="outline" disabled={!text()} onClick={() => copyText(text(), t('Log copiado.'))}>
                            {t('Copiar')}
                        </Button>
                        <Button kind="outline" disabled={packing()} onClick={packLogs}>
                            {packing() ? t('Empacotando…') : t('Empacotar logs')}
                        </Button>
                    </div>
                }
            >
                {playing() === props.id ? t('Log ao vivo') : t('Log da última partida')}
            </SectionTitle>
            <Show when={text()} fallback={<p class="text-sm text-soft">{t('O port ainda não escreveu nada.')}</p>}>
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
