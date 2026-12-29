import { createResource, For, Match, Show, Switch } from 'solid-js';
import { Meter } from '@/components/Meter';
import { Metric } from '@/components/Metric';
import { Note } from '@/components/Note';
import { Placeholder } from '@/components/Placeholder';
import { SectionTitle } from '@/components/SectionTitle';
import alert from '@/icons/circle-alert.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import search from '@/icons/search-01.svg?raw';
import { LabCredit } from '@/launcher/LabCredit';
import { boot, LAB_SITE } from '@/launcher/store';
import type { Estimate, EstimatesView, LabStats, StatsView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { day, decimal, percent } from '@/lib/format';
import { locale, Rich, t, tn } from '@/lib/i18n';

const FEW = 20;

const shortDay = (iso: string) =>
    new Date(`${iso.slice(0, 10)}T12:00:00`).toLocaleDateString(locale(), { day: '2-digit', month: '2-digit' });

function ByCard(props: { stats: LabStats; mine: string | null }) {
    const max = () => Math.max(...props.stats.byCard.map((c) => c.median), 1);
    return (
        <>
            <SectionTitle>{t('FPS por placa')}</SectionTitle>
            <div class="flex flex-col gap-1.5">
                <For each={props.stats.byCard}>
                    {(c) => (
                        <div
                            class="flex h-10 shrink-0 items-center gap-4 rounded-field px-4 text-sm panel"
                            classList={{ 'border-flame/60': c.card === props.mine }}
                        >
                            <span class="w-40 shrink-0 truncate font-semibold text-strong">
                                {c.card}
                                <Show when={c.card === props.mine}>
                                    <span class="ml-2 text-xs font-medium text-flame">{t('sua placa')}</span>
                                </Show>
                            </span>
                            <Meter value={c.median / max()} class="flex-1" />
                            <span class="w-16 text-right font-semibold text-strong tabular-nums">
                                {decimal(c.median, 0)} FPS
                            </span>
                            <span class="w-20 text-right text-xs text-soft tabular-nums">
                                {tn(c.n, '1 relato', '{n} relatos')}
                            </span>
                        </div>
                    )}
                </For>
            </div>
            <Show when={!props.mine && boot()?.system.gpu}>
                {(gpu) => (
                    <Note>{t('A sua placa ({gpu}) não está entre as mais relatadas deste port.', { gpu: gpu() })}</Note>
                )}
            </Show>
        </>
    );
}

function Vram(props: { stats: LabStats }) {
    const mine = () => {
        const v = boot()?.system.vramGb;
        if (v == null) return null;
        return props.stats.vram.reduce<number | null>(
            (best, c) => (best == null || Math.abs(c.gb - v) < Math.abs(best - v) ? c.gb : best),
            null
        );
    };
    return (
        <>
            <SectionTitle>{t('Faltou memória de vídeo (VRAM)')}</SectionTitle>
            <div class="flex flex-col gap-1.5">
                <For each={props.stats.vram.filter((c) => c.reports >= 3)}>
                    {(c) => (
                        <div
                            class="flex h-10 shrink-0 items-center gap-4 rounded-field px-4 text-sm panel"
                            classList={{ 'border-flame/60': c.gb === mine() }}
                        >
                            <span class="w-40 shrink-0 font-semibold text-strong">
                                {t('Placa de {gb} GB', { gb: decimal(c.gb, 0) })}
                                <Show when={c.gb === mine()}>
                                    <span class="ml-2 text-xs font-medium text-flame">{t('a sua')}</span>
                                </Show>
                            </span>
                            <Meter value={c.out / c.reports} class="flex-1" />
                            <span class="w-16 text-right font-semibold text-strong tabular-nums">
                                {percent(c.out / c.reports)}
                            </span>
                            <span class="w-20 text-right text-xs text-soft tabular-nums">
                                {t('{n} de {total}', { n: c.out, total: c.reports })}
                            </span>
                        </div>
                    )}
                </For>
            </div>
            <Note>
                {t('Quantos relatos de cada tamanho de placa ficaram sem VRAM. No total, {out} de {total}.', {
                    out: props.stats.vramOut,
                    total: props.stats.vramAnswered
                })}
            </Note>
        </>
    );
}

function Daily(props: { stats: LabStats }) {
    const max = () => Math.max(...props.stats.daily.map((d) => d.median), 1);
    return (
        <Show when={props.stats.daily.length > 1}>
            <SectionTitle>{t('FPS por dia')}</SectionTitle>
            <div class="flex flex-col gap-2 rounded-card p-5 panel">
                <div class="flex items-baseline justify-between text-xs text-soft tabular-nums">
                    <span>{t('mediana de cada dia')}</span>
                    <span>{t('máx. {fps} FPS', { fps: decimal(max(), 0) })}</span>
                </div>
                <div class="flex h-32 items-end gap-1 border-b border-line">
                    <For each={props.stats.daily}>
                        {(d) => (
                            <div
                                class="group relative flex h-full flex-1 items-end justify-center"
                                title={tn(d.n, '{date}: {fps} FPS (1 relato)', '{date}: {fps} FPS ({n} relatos)', {
                                    date: day(d.day),
                                    fps: decimal(d.median)
                                })}
                            >
                                <div
                                    class="w-3/5 max-w-6 rounded-t-tag bg-soft transition-colors group-hover:bg-flame"
                                    style={{ height: `${(d.median / max()) * 100}%` }}
                                />
                                <span class="pointer-events-none absolute -top-5 left-1/2 hidden -translate-x-1/2 text-caption font-semibold whitespace-nowrap text-strong tabular-nums group-hover:block">
                                    {decimal(d.median, 0)}
                                </span>
                            </div>
                        )}
                    </For>
                </div>
                <div class="flex justify-between text-xs text-soft tabular-nums">
                    <span>{shortDay(props.stats.daily[0].day)}</span>
                    <span>{shortDay(props.stats.daily[props.stats.daily.length - 1].day)}</span>
                </div>
            </div>
            <Note>{t('Passe o mouse numa barra para ver o FPS e os relatos do dia.')}</Note>
        </Show>
    );
}

export function HowItRuns(props: { id: string }) {
    const [view] = createResource(
        () => props.id,
        (id) => call<StatsView | null>('lab_stats', { id })
    );

    return (
        <div class="flex flex-col gap-5">
            <Switch>
                <Match when={view.state === 'errored'}>
                    <Placeholder
                        icon={alert}
                        title={t('Não foi possível carregar os relatos')}
                        text={reason(view.error)}
                    />
                </Match>
                <Match when={!settled(view) && view.state !== 'ready'}>
                    <Placeholder icon={hourglass} title={t('Carregando os relatos do PortWatch…')} />
                </Match>
                <Match when={!settled(view)?.stats}>
                    <Placeholder
                        icon={search}
                        title={t('Ainda não há relatos deste port')}
                        text={t('O PortWatch só mostra estes números quando o port está em teste.')}
                    />
                </Match>
                <Match when={settled(view)?.stats}>
                    {(stats) => (
                        <>
                            <Show when={stats().fpsN < FEW}>
                                <div class="flex items-center gap-3 rounded-card p-4 text-sm panel">
                                    <b class="text-strong">{t('Poucos relatos ({n}).', { n: stats().fpsN })}</b>
                                    <span class="text-soft">
                                        {t('Os números ainda mudam muito a cada relato novo.')}
                                    </span>
                                </div>
                            </Show>
                            <dl class="grid shrink-0 grid-cols-4 gap-3">
                                <Metric
                                    label={t('FPS mediano')}
                                    value={decimal(stats().fpsMedian, 0)}
                                    suffix={
                                        stats().fpsP25 != null
                                            ? ` ${decimal(stats().fpsP25, 0)}–${decimal(stats().fpsP75, 0)}`
                                            : undefined
                                    }
                                />
                                <Metric label={t('Relatos')} value={stats().reports.toLocaleString(locale())} />
                                <Metric
                                    label={t('Sessões sem queda')}
                                    value={stats().sessions ? percent(stats().crashFree / stats().sessions) : '—'}
                                />
                                <Metric label={t('Quedas por hora')} value={decimal(stats().crashesPerHour, 2)} />
                            </dl>
                            <Show when={stats().byCard.length}>
                                <ByCard stats={stats()} mine={settled(view)?.mine ?? null} />
                            </Show>
                            <Show when={stats().vram.length}>
                                <Vram stats={stats()} />
                            </Show>
                            <Daily stats={stats()} />
                        </>
                    )}
                </Match>
            </Switch>
            <footer class="flex items-center gap-3 text-xs text-soft">
                <span class="flex-1">
                    {settled(view)?.stats
                        ? t('Relatos dos testers do PortWatch nos últimos {days} dias, sem nomes.', {
                              days: settled(view)?.stats?.days ?? 0
                          })
                        : t('Relatos dos testers do PortWatch, sem nomes.')}
                </span>
                <LabCredit href={`${LAB_SITE}#${props.id}`} />
            </footer>
        </div>
    );
}

export const estimateTitle = (e: Estimate) =>
    t('Estimativa: mediana de {n} relatos de {basis}. 80% deles ficaram entre {low} e {high} FPS.', {
        n: e.reports,
        basis: e.basis,
        low: decimal(e.low, 0),
        high: decimal(e.high, 0)
    });

export function EstimateCard(props: { id: string }) {
    const [view] = createResource(() => call<EstimatesView | null>('lab_estimates'));
    const estimate = () => settled(view)?.estimates[props.id];
    const compared = () => {
        const v = settled(view);
        return [v?.card ?? v?.gpu, v?.cpu].filter(Boolean).join(' · ');
    };

    return (
        <Show when={view.state !== 'ready' || settled(view)}>
            <SectionTitle>{t('Quanto vou rodar?')}</SectionTitle>
            <Switch>
                <Match when={view.state === 'errored'}>
                    <Note>{t('Estimativa indisponível. {error}', { error: reason(view.error) })}</Note>
                </Match>
                <Match when={!settled(view)}>
                    <Note>{t('Calculando a estimativa para o seu PC…')}</Note>
                </Match>
                <Match when={!estimate()}>
                    <Note>{t('Ainda não há relatos suficientes de PCs parecidos com o seu para estimar.')}</Note>
                </Match>
                <Match when={estimate()}>
                    {(e) => (
                        <div class="flex items-center gap-6 rounded-card p-5 panel">
                            <div class="flex shrink-0 flex-col items-center">
                                <span class="text-3xl heading tabular-nums">≈ {decimal(e().fps, 0)}</span>
                                <span class="text-caption font-medium text-soft">FPS</span>
                            </div>
                            <div class="flex min-w-0 flex-1 flex-col gap-1 text-sm">
                                <span>
                                    <Rich
                                        text="Faixa provável: {range}"
                                        parts={{
                                            range: () => (
                                                <b class="text-strong tabular-nums">
                                                    {t('{low} a {high} FPS', {
                                                        low: decimal(e().low, 0),
                                                        high: decimal(e().high, 0)
                                                    })}
                                                </b>
                                            )
                                        }}
                                    />
                                </span>
                                <span class="text-soft">
                                    {t('Estimativa, não garantia: mediana de {n} relatos de {basis}.', {
                                        n: e().reports,
                                        basis: e().basis
                                    })}
                                    <Show when={e().vramOut > 0}>
                                        {` ${t('{n} de {total} desses PCs ficaram sem VRAM.', { n: e().vramOut, total: e().vramOf })}`}
                                    </Show>
                                </span>
                                <Show when={compared()}>
                                    <span class="truncate text-xs text-soft">
                                        {t('Seu PC: {parts}', { parts: compared() })}
                                    </span>
                                </Show>
                            </div>
                            <LabCredit href={`${LAB_SITE}fps/`} />
                        </div>
                    )}
                </Match>
            </Switch>
        </Show>
    );
}
