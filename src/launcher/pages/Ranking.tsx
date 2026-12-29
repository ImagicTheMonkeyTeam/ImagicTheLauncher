import { createMemo, createResource, createSignal, For, Match, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Note } from '@/components/Note';
import { PageHeader } from '@/components/PageHeader';
import { Placeholder } from '@/components/Placeholder';
import { SectionTitle } from '@/components/SectionTitle';
import { Segmented } from '@/components/Segmented';
import { Tag } from '@/components/Tag';
import alert from '@/icons/circle-alert.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import reload from '@/icons/refresh-cw.svg?raw';
import search from '@/icons/search-01.svg?raw';
import ranking from '@/icons/trophy.svg?raw';
import { estimateTitle } from '@/launcher/pages/HowItRuns';
import {
    busy as anyBusy,
    boot,
    catalog,
    following,
    installsHere,
    labOn,
    launching,
    openAndPlay,
    playing,
    portName,
    refetchCatalog,
    setPage,
    shownTag
} from '@/launcher/store';
import type { Estimate, EstimatesView, Row } from '@/launcher/types';
import { call, open, reason, settled } from '@/lib/api';
import { day, decimal, percent } from '@/lib/format';
import { keepScroll } from '@/lib/hooks';
import { locale, t, tn } from '@/lib/i18n';

const SITE = 'https://portwatch-vi.xyz/';
// Below 1280 px VRAM/RAM and Testers step out, so the port name keeps room.
const COLUMNS =
    'grid-cols-[2.5rem_minmax(0,1fr)_4.5rem_6rem_5rem_5rem] xl:grid-cols-[2.5rem_minmax(0,1fr)_4.5rem_6rem_5rem_5rem_7rem_5rem]';
const WIDE = 'max-xl:hidden';
// Kept across pages: opening a port and coming back keeps the filter.
const [filter, setFilter] = createSignal<'all' | 'mine' | 'following'>('all');

const FEATURES: Record<string, string> = {
    lighting: /* t */ 'Luz',
    shadows: /* t */ 'Sombras',
    textures: /* t */ 'Texturas',
    characters: /* t */ 'Personagens',
    vegetation: /* t */ 'Vegetação',
    water: /* t */ 'Água',
    sky: /* t */ 'Céu',
    reflections: /* t */ 'Reflexos',
    raytracing: 'Ray tracing',
    vehicles: /* t */ 'Carros',
    hud: 'HUD'
};

// PortWatch sends 0 while a port has too few reports for a score: show "—", not a broken port.
export const scoreText = (row: Row) => (row.score ? decimal(row.score) : '—');
export const worksText = (row: Row) => (row.score ? percent(row.works) : '—');

export const features = (row: Row) =>
    Object.entries(row.features)
        .map(([key, value]) => ({ label: t(FEATURES[key] ?? key), value }))
        .sort((a, b) => b.value - a.value);

export const fpsRange = (row: Row) =>
    row.fpsRange
        ? t('{low} a {high} FPS', { low: decimal(row.fpsRange[0], 0), high: decimal(row.fpsRange[1], 0) })
        : null;

export const missingReports = (row: Row) => (row.fpsMine == null && row.need?.perf ? row.need.perf : null);

const DOWN =
    /* t */ 'O autor ou o GitHub tirou este port do ar: não dá mais para baixar. Quem já instalou continua jogando.';
export const HELD = /* t */ 'A equipe do PortWatch congelou a nota deste port enquanto revisa os relatos.';
export const BURST =
    /* t */ 'Muitos relatos recentes vieram de contas com menos de 2 dias. O PortWatch trata isso como possível ataque de votos.';

const worksTitle = (row: Row) => {
    const list = features(row);
    return list.length
        ? t('O que funciona, pela nota dos testers: {list}', {
              list: list.map((f) => `${f.label} ${percent(f.value)}`).join(' · ')
          })
        : undefined;
};

const fpsTitle = (row: Row) => {
    const missing = missingReports(row);
    if (missing)
        return row.need?.cards
            ? t('O PortWatch só mede o FPS depois de mais {n} relatos e {cards} placas diferentes.', {
                  n: missing,
                  cards: row.need.cards
              })
            : tn(
                  missing,
                  'O PortWatch só mede o FPS depois de mais 1 relato.',
                  'O PortWatch só mede o FPS depois de mais {n} relatos.'
              );
    const range = fpsRange(row);
    return range ? t('Faixa relatada: {range}', { range }) : undefined;
};

const openRow = (row: Row) => setPage({ name: 'port', id: row.id });

const mine = (row: Row) => {
    const vendor = boot()?.vendor;
    const stat = vendor === 'nvidia' ? row.nvidia : vendor === 'amd' ? row.amd : vendor === 'intel' ? row.intel : null;
    return stat && stat.reports > 0 ? stat.reports : null;
};

const memory = (row: Row) =>
    row.vramGb == null && row.ramGb == null ? '—' : `${decimal(row.vramGb, 0)} / ${decimal(row.ramGb, 0)} GB`;

function Podium(props: { rows: Row[] }) {
    return (
        <div class="grid shrink-0 grid-cols-3 gap-4">
            <For each={props.rows}>
                {(row, index) => (
                    <button
                        type="button"
                        class="flex cursor-pointer flex-col gap-3 rounded-card p-4 text-left panel pressable"
                        onClick={() => openRow(row)}
                    >
                        <div class="flex items-center justify-between gap-3">
                            <span
                                class="text-3xl heading"
                                classList={{
                                    'text-warn': index() === 0,
                                    'text-second': index() === 1,
                                    'text-third': index() === 2
                                }}
                            >
                                #{index() + 1}
                            </span>
                            <Show when={row.installed}>
                                {(tag) => (
                                    <Tag tone="ok" title={t('Versão instalada')}>
                                        {shownTag(tag())}
                                    </Tag>
                                )}
                            </Show>
                            <Show when={!row.installed && row.down}>
                                <Tag tone="bad" title={t(DOWN)}>
                                    {t('Fora do ar')}
                                </Tag>
                            </Show>
                            <Show when={!row.installable}>
                                <span class="text-xs text-soft">{t('só no PortWatch')}</span>
                            </Show>
                        </div>
                        <span class="truncate text-lg heading">{row.name}</span>
                        <div class="flex gap-5 text-sm text-soft">
                            <span>
                                {t('Nota')} <b class="text-ink tabular-nums">{scoreText(row)}</b>
                            </span>
                            <span>
                                FPS <b class="text-ink tabular-nums">{decimal(row.fpsMine)}</b>
                            </span>
                            <span>
                                {t('Funciona')} <b class="text-ink tabular-nums">{worksText(row)}</b>
                            </span>
                        </div>
                    </button>
                )}
            </For>
        </div>
    );
}

function RankRow(props: { row: Row; position: number; estimate?: Estimate }) {
    const row = () => props.row;
    return (
        <button
            type="button"
            class={`grid h-12 w-full shrink-0 cursor-pointer items-center gap-3 rounded-field px-4 text-left text-sm panel pressable ${COLUMNS}`}
            onClick={() => openRow(row())}
        >
            <span class="font-semibold text-soft tabular-nums">{props.position}</span>
            <span class="flex min-w-0 items-center gap-2" title={row().name}>
                <span class="min-w-[5rem] truncate font-semibold text-strong">{row().name}</span>
                <span class="flex min-w-0 shrink-[4] items-center gap-2 overflow-hidden">
                    <Show when={row().installed}>
                        <Tag tone="ok">{shownTag(row().installed ?? '')}</Tag>
                    </Show>
                    <Show when={row().down}>
                        <Tag tone="bad" title={t(DOWN)}>
                            {t('Fora do ar')}
                        </Tag>
                    </Show>
                    <Show when={row().retired}>
                        <Tag tone="plain">{t('Aposentado')}</Tag>
                    </Show>
                    <Show when={row().held}>
                        <Tag tone="plain" title={t(HELD)}>
                            {t('Em revisão')}
                        </Tag>
                    </Show>
                    <Show when={row().burst}>
                        <Tag tone="bad" title={t(BURST)}>
                            {t('Nota sob suspeita')}
                        </Tag>
                    </Show>
                    <Show when={!row().installable}>
                        <span class="truncate text-xs text-soft">{t('só no PortWatch')}</span>
                    </Show>
                    <Show when={filter() === 'mine' && row().fits && row().fitNote}>
                        {(note) => (
                            <Tag tone="plain" title={note()}>
                                {t('No limite')}
                            </Tag>
                        )}
                    </Show>
                </span>
            </span>
            <span class="font-semibold text-strong tabular-nums">{scoreText(row())}</span>
            <span
                class="truncate tabular-nums"
                title={props.estimate ? estimateTitle(props.estimate) : fpsTitle(row())}
            >
                <Show
                    when={!props.estimate}
                    fallback={<span class="text-strong">≈ {decimal(props.estimate?.fps, 0)}</span>}
                >
                    <Show
                        when={missingReports(row())}
                        fallback={
                            <>
                                {decimal(row().fpsMine)}
                                <Show when={mine(row())}>{(n) => <span class="text-xs text-soft"> ({n()})</span>}</Show>
                            </>
                        }
                    >
                        {(n) => (
                            <span class="text-xs text-soft">{tn(n(), 'falta 1 relato', 'faltam {n} relatos')}</span>
                        )}
                    </Show>
                </Show>
            </span>
            <span class="tabular-nums" title={worksTitle(row())}>
                {worksText(row())}
            </span>
            <span class="tabular-nums">{decimal(row().crashesPerHour, 2)}</span>
            <span class={`tabular-nums ${WIDE}`}>{memory(row())}</span>
            <span class={`text-soft tabular-nums ${WIDE}`}>{row().testers.toLocaleString(locale())}</span>
        </button>
    );
}

/** Ports installed on this PC, from our own settings: one click to play, even with the PortWatch offline. */
function Installed() {
    const ids = () => {
        const last = boot()?.settings.selected;
        return Object.keys(installsHere()).sort((a, b) => Number(b === last) - Number(a === last));
    };
    return (
        <Show when={ids().length}>
            <section class="flex w-full shrink-0 flex-col gap-3">
                <SectionTitle>{t('Seus ports')}</SectionTitle>
                <div class="grid grid-cols-[repeat(auto-fill,minmax(18rem,1fr))] gap-2">
                    <For each={ids()}>
                        {(id) => (
                            <div class="flex items-center gap-3 rounded-field py-2 pr-2 pl-4 panel">
                                <button
                                    type="button"
                                    class="flex min-w-0 flex-1 cursor-pointer items-center gap-2 text-left text-sm"
                                    onClick={() => setPage({ name: 'port', id })}
                                >
                                    <span class="truncate font-semibold text-strong hover:underline">
                                        {portName(id)}
                                    </span>
                                    <Tag tone="ok">{shownTag(installsHere()[id]?.tag ?? '')}</Tag>
                                </button>
                                <Button
                                    disabled={anyBusy() || !!playing() || !!launching()}
                                    onClick={() => openAndPlay(id)}
                                >
                                    {launching() === id ? t('Abrindo…') : t('Jogar')}
                                </Button>
                            </div>
                        )}
                    </For>
                </div>
            </section>
        </Show>
    );
}

export function Ranking() {
    const [estimates] = createResource(
        () => labOn() && filter() === 'mine',
        () => call<EstimatesView | null>('lab_estimates')
    );
    const estimate = (id: string) => (filter() === 'mine' ? settled(estimates)?.estimates[id] : undefined);
    const rows = createMemo(() => {
        const list = settled(catalog)?.rows ?? [];
        if (filter() === 'following') return list.filter((r) => following().includes(r.id));
        return filter() === 'mine' ? list.filter((r) => r.fits || estimate(r.id)) : list;
    });
    /** "Para o meu PC": the ports left out, each with the reason. */
    const left = createMemo(() =>
        filter() === 'mine' ? (settled(catalog)?.rows ?? []).filter((r) => !(r.fits || estimate(r.id))) : []
    );
    const anyEstimate = () => Object.keys(settled(estimates)?.estimates ?? {}).length > 0;

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader
                icon={ranking}
                title={t('Ranking')}
                subtitle={t('Ports para PC, pela nota do PortWatch')}
                actions={
                    <>
                        <Segmented
                            items={[
                                { value: 'all', label: t('Todos') },
                                { value: 'mine', label: t('Para o meu PC') },
                                { value: 'following', label: t('Seguindo') }
                            ]}
                            active={filter()}
                            onSelect={setFilter}
                        />
                        <Button
                            kind="outline"
                            square
                            disabled={catalog.loading}
                            title={t('Recarregar o ranking')}
                            onClick={() => refetchCatalog(true)}
                        >
                            <Glyph svg={reload} class={`size-4 ${catalog.loading ? 'animate-spin' : ''}`} />
                            <span class="sr-only">{t('Recarregar')}</span>
                        </Button>
                    </>
                }
            />
            <Switch>
                <Match when={catalog.state === 'errored'}>
                    <div class="flex flex-1 flex-col items-center justify-center">
                        <Placeholder
                            icon={alert}
                            title={t('Não foi possível carregar o ranking')}
                            text={reason(catalog.error)}
                        />
                        <Button kind="outline" onClick={() => refetchCatalog(true)}>
                            {t('Tentar de novo')}
                        </Button>
                        <Installed />
                    </div>
                </Match>
                <Match when={!settled(catalog)}>
                    <Placeholder class="flex-1" icon={hourglass} title={t('Carregando o ranking…')} />
                </Match>
                <Match when={settled(catalog)}>
                    {(view) => (
                        <>
                            <Show when={view().stale}>
                                <Note>
                                    {t('Dados de {date}, sem conexão.', {
                                        date: day(new Date(view().saved * 1000).toISOString())
                                    })}
                                </Note>
                            </Show>
                            <Show when={filter() === 'all'}>
                                <Installed />
                            </Show>
                            <Show when={filter() === 'all' && rows().length >= 3}>
                                <Podium rows={rows().slice(0, 3)} />
                            </Show>
                            <Show when={filter() === 'mine' && labOn()}>
                                <Note>
                                    {estimates.loading
                                        ? t('Calculando a estimativa de FPS para o seu PC…')
                                        : estimates.error
                                          ? t('Estimativa indisponível. {error}', { error: reason(estimates.error) })
                                          : anyEstimate()
                                            ? t(
                                                  '≈ é a nossa estimativa de FPS para o seu PC, pelos relatos de PCs parecidos no PortWatch. Passe o mouse para ver quantos relatos.'
                                              )
                                            : t(
                                                  'Ainda não há relatos de PCs parecidos com o seu no PortWatch para estimar o FPS.'
                                              )}
                                </Note>
                            </Show>
                            <div class={`grid shrink-0 gap-3 px-4 text-caption font-medium text-soft ${COLUMNS}`}>
                                <span>#</span>
                                <span>Port</span>
                                <span>{t('Nota')}</span>
                                <span>FPS</span>
                                <span>{t('Funciona')}</span>
                                <span>{t('Quedas/h')}</span>
                                <span class={WIDE}>VRAM/RAM</span>
                                <span class={WIDE}>{t('Testers')}</span>
                            </div>
                            <Show
                                when={rows().length}
                                fallback={
                                    <Placeholder
                                        class="flex-1"
                                        icon={search}
                                        title={
                                            {
                                                mine: t('Nenhum port para o seu PC'),
                                                following: t('Você ainda não segue nenhum port'),
                                                all: t('Nenhum port no ranking')
                                            }[filter()]
                                        }
                                        text={
                                            {
                                                mine: t(
                                                    'Nenhum port jogável cabe na sua placa e na sua memória. Veja abaixo o que ficou de fora e por quê.'
                                                ),
                                                following: t(
                                                    'Abra um port e clique em Seguir: quando sair versão nova, o launcher avisa.'
                                                ),
                                                all: t('O PortWatch não listou nenhum port agora.')
                                            }[filter()]
                                        }
                                    />
                                }
                            >
                                <div
                                    ref={keepScroll('ranking')}
                                    class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto px-2 pt-2 pb-6 fade-tail"
                                >
                                    <For each={rows()}>
                                        {(row, i) => (
                                            <RankRow row={row} position={i() + 1} estimate={estimate(row.id)} />
                                        )}
                                    </For>
                                </div>
                            </Show>
                            <Show when={left().length}>
                                <details class="shrink-0 rounded-card px-4 py-3 text-sm panel">
                                    <summary class="cursor-pointer text-soft">
                                        {t('Fora do filtro ({n}): por que cada um ficou de fora', { n: left().length })}
                                    </summary>
                                    <ul class="mt-2 flex max-h-48 flex-col gap-1.5 overflow-y-auto">
                                        <For each={left()}>
                                            {(row) => (
                                                <li class="flex gap-2">
                                                    <button
                                                        type="button"
                                                        class="shrink-0 cursor-pointer font-semibold text-strong hover:underline"
                                                        onClick={() => openRow(row)}
                                                    >
                                                        {row.name}
                                                    </button>
                                                    <span class="text-soft">
                                                        {row.fitNote ?? t('Sem dados para comparar com o seu PC.')}
                                                    </span>
                                                </li>
                                            )}
                                        </For>
                                    </ul>
                                </details>
                            </Show>
                            <footer class="flex shrink-0 items-center gap-4 text-xs text-soft">
                                <span>{t('Atualizado em {date}', { date: day(view().updated) })}</span>
                                <span>{t('{n} testers', { n: view().testers.toLocaleString(locale()) })}</span>
                                <span>{t('{n} relatos', { n: view().reports.toLocaleString(locale()) })}</span>
                                <span class="flex-1" />
                                <button type="button" class="link" onClick={() => open(SITE)}>
                                    {t('Dados: PortWatch')}
                                </button>
                            </footer>
                        </>
                    )}
                </Match>
            </Switch>
        </section>
    );
}
