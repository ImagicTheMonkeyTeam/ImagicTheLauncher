import { createMemo, createResource, createSignal, For, Match, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Meter } from '@/components/Meter';
import { Note } from '@/components/Note';
import { PageHeader } from '@/components/PageHeader';
import { Placeholder } from '@/components/Placeholder';
import { SectionTitle } from '@/components/SectionTitle';
import { Segmented } from '@/components/Segmented';
import { Tag } from '@/components/Tag';
import { Toggle } from '@/components/Toggle';
import alert from '@/icons/circle-alert.svg?raw';
import copy from '@/icons/copy.svg?raw';
import discord from '@/icons/discord.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import reload from '@/icons/refresh-cw.svg?raw';
import search from '@/icons/search-01.svg?raw';
import group from '@/icons/user-group.svg?raw';
import { busy as anyBusy, copyText, installPort, playing, progress, pushBanner } from '@/launcher/store';
import type { PinnedServer, Server, ServersView, SixmView } from '@/launcher/types';
import { call, open, reason, settled } from '@/lib/api';
import { ago, megabytes } from '@/lib/format';
import { keepScroll } from '@/lib/hooks';

const COLUMNS = 'grid-cols-[minmax(0,1fr)_6rem_10rem]';

const SIXM = 'fastermp';

function SixmClient() {
    const [view, { refetch }] = createResource(() => call<SixmView>('sixm_view'));
    const busy = () => progress()[SIXM];
    const v = () => settled(view);
    const outdated = () => v()?.present && v()?.latest && v()?.latest !== v()?.installed;
    const install = async () => {
        await installPort(SIXM);
        refetch();
    };
    const [opening, setOpening] = createSignal(false);
    const launch = () => {
        setOpening(true);
        call('sixm_open')
            .then(() => {
                pushBanner({ id: 'sixm-open', tone: 'success', text: 'Abrindo o 6M…' });
                // O 6M leva uns segundos para aparecer: o botão espera para não abrir duas vezes.
                setTimeout(() => setOpening(false), 5000);
            })
            .catch((e) => {
                pushBanner({ id: 'sixm-open', tone: 'danger', text: reason(e) });
                setOpening(false);
            });
    };
    const status = () => {
        const s = v();
        if (view.state === 'errored') return reason(view.error);
        if (!s) return 'Conferindo a versão do 6M…';
        const latest = s.latest ? `disponível ${s.latest}` : 'sem conexão com fastermp.app';
        return s.present ? `Instalado ${s.installed} · ${latest}` : `Não instalado · ${latest}`;
    };

    return (
        <div class="flex shrink-0 flex-col gap-2 rounded-card px-4 py-2.5 panel">
            <div class="flex items-center gap-4">
                <div class="flex min-w-0 flex-1 flex-col">
                    <span class="truncate text-sm">
                        <b class="heading mr-2">Cliente 6M (FasterMP)</b>
                        <span class="text-soft">{status()}</span>
                    </span>
                    <span class="truncate text-xs text-soft">
                        <Show when={v()?.gameDir !== false} fallback="Escolha a pasta do jogo em Configurações.">
                            Baixado direto do site oficial do projeto (fastermp.app).
                        </Show>
                    </span>
                </div>
                <Show when={v()?.present}>
                    <Button kind="outline" disabled={opening() || anyBusy() || !!playing()} onClick={launch}>
                        {opening() ? 'Abrindo…' : 'Abrir 6M'}
                    </Button>
                </Show>
                <Show when={!v()?.present || outdated()}>
                    <Button disabled={!v()?.latest || !v()?.gameDir || anyBusy() || !!playing()} onClick={install}>
                        {outdated() ? 'Atualizar 6M' : 'Instalar 6M'}
                    </Button>
                </Show>
            </div>
            <Show when={busy()}>
                {(p) => (
                    <div class="flex items-center gap-3 text-xs text-soft">
                        <Meter
                            class={`flex-1 ${p().total ? '' : 'animate-pulse'}`}
                            value={p().total ? p().done / (p().total ?? 1) : 1}
                        />
                        <span class="tabular-nums">
                            {p().phase === 'baixando' && p().done ? megabytes(p().done) : p().phase}
                        </span>
                    </div>
                )}
            </Show>
        </div>
    );
}

function Featured(props: { pinned: PinnedServer; onCopy: (join: string) => void }) {
    const s = () => props.pinned.server;
    return (
        <div class="flex shrink-0 flex-col gap-3 panel rounded-card p-5 border-flame/45">
            <div class="flex items-center gap-3">
                <Tag tone="accent">{props.pinned.sponsored ? 'Patrocinado' : 'Recomendado'}</Tag>
                <Show when={!s()}>
                    <Tag tone="plain">Offline agora</Tag>
                </Show>
                <span class="min-w-0 flex-1 truncate text-lg heading" title={s()?.name ?? props.pinned.name}>
                    {s()?.name ?? props.pinned.name}
                </span>
                <Show when={s()}>
                    {(live) => (
                        <span class="text-sm tabular-nums">
                            <b class="text-strong">{live().players}</b>
                            <Show when={live().maxPlayers}>{(max) => <span class="text-soft"> / {max()}</span>}</Show>
                            <span class="text-soft"> jogadores</span>
                        </span>
                    )}
                </Show>
            </div>
            <Show
                when={s()}
                fallback={
                    <p class="text-sm text-soft">Este servidor não está na lista pública agora. Veja no Discord.</p>
                }
            >
                {(live) => (
                    <>
                        <Show when={live().description}>
                            <p class="text-sm leading-relaxed text-soft">{live().description}</p>
                        </Show>
                        <Show when={live().tags.length}>
                            <div class="flex flex-wrap gap-1.5">
                                <For each={live().tags}>{(t) => <Tag tone="plain">{t}</Tag>}</For>
                            </div>
                        </Show>
                    </>
                )}
            </Show>
            <div class="flex gap-2">
                <Show when={s()}>
                    {(live) => (
                        <Button kind="outline" onClick={() => props.onCopy(live().join)}>
                            <Glyph svg={copy} class="size-4" />
                            Copiar endereço
                        </Button>
                    )}
                </Show>
                <Show when={props.pinned.discord}>
                    {(url) => (
                        <Button kind="outline" onClick={() => open(url())}>
                            <Glyph svg={discord} class="size-4" />
                            Discord
                        </Button>
                    )}
                </Show>
            </div>
        </div>
    );
}

const PLATFORMS: Record<Server['platform'], string> = {
    fastermp: 'FasterMP',
    vimp: 'VI:MP',
    americasm: 'AmericasM',
    leonidamp: 'LeonidaMP'
};
const ACCESS = { whitelist: 'Whitelist', password: 'Senha' };
type Platform = 'all' | Server['platform'];

function ServerRow(props: { server: Server; onCopy: (join: string) => void }) {
    const s = () => props.server;
    return (
        // content-visibility: com centenas de linhas, só as visíveis são desenhadas.
        <div
            class={`grid shrink-0 items-center gap-3 rounded-field px-4 py-3 text-sm panel [contain-intrinsic-size:auto_4rem] [content-visibility:auto] ${COLUMNS}`}
        >
            <div class="flex min-w-0 flex-col gap-1">
                <span class="flex min-w-0 items-center gap-2">
                    <span class="truncate font-semibold text-strong" title={s().name}>
                        {s().name}
                    </span>
                    <Tag tone="plain">{PLATFORMS[s().platform]}</Tag>
                    <Show when={s().access}>{(a) => <Tag>{ACCESS[a()]}</Tag>}</Show>
                </span>
                <span class="truncate text-xs text-soft" title={s().description}>
                    {s().tags.length ? s().tags.join(' · ') : s().description}
                </span>
            </div>
            <span class="tabular-nums">
                <b class="text-strong">{s().players}</b>
                <Show when={s().maxPlayers}>{(max) => <span class="text-soft"> / {max()}</span>}</Show>
            </span>
            <Show
                when={s().web}
                fallback={
                    <Button kind="outline" onClick={() => props.onCopy(s().join)}>
                        <Glyph svg={copy} class="size-4" />
                        Endereço
                    </Button>
                }
            >
                <Button kind="outline" onClick={() => open(s().join)}>
                    Abrir página
                </Button>
            </Show>
        </div>
    );
}

// Kept across pages, like the Ranking filter.
const [query, setQuery] = createSignal('');
const [platform, setPlatform] = createSignal<Platform>('all');
const [portuguese, setPortuguese] = createSignal(false);

export function Servers() {
    const [force, setForce] = createSignal({ force: false });
    const [view] = createResource(force, (r) => call<ServersView>('servers_load', r));
    const matches = (texts: string[]) => {
        const q = query().trim().toLowerCase();
        return !q || texts.some((t) => t.toLowerCase().includes(q));
    };
    // Busca e idioma primeiro: a contagem de cada plataforma é o que o filtro dela vai mostrar.
    const found = createMemo(() =>
        (settled(view)?.servers ?? []).filter(
            (s) => (!portuguese() || s.portuguese) && matches([s.name, s.description, ...s.tags])
        )
    );
    const list = createMemo(() => found().filter((s) => platform() === 'all' || s.platform === platform()));
    const segments = () =>
        (['all', ...Object.keys(PLATFORMS)] as Platform[]).map((value) => ({
            value,
            label:
                value === 'all'
                    ? `Todos ${found().length}`
                    : `${PLATFORMS[value]} ${found().filter((s) => s.platform === value).length}`
        }));
    const filters = () =>
        [
            platform() === 'all' ? null : PLATFORMS[platform() as Server['platform']],
            portuguese() ? 'Em português' : null
        ].filter(Boolean);
    const featured = () =>
        (settled(view)?.featured ?? []).filter((f) =>
            matches([f.name, f.server?.name ?? '', f.server?.description ?? '', ...(f.server?.tags ?? [])])
        );
    const online = () => list().reduce((n, s) => n + s.players, 0);

    const copyJoin = (join: string) => copyText(join, `Endereço ${join} copiado.`);

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader
                icon={group}
                title="Servidores"
                subtitle="Servidores de todas as plataformas, só para consulta"
                actions={
                    <>
                        <label class="flex h-10 w-64 items-center gap-2 rounded-field px-3 panel focus-within:border-flame">
                            <Glyph svg={search} class="size-4 text-soft" />
                            <input
                                type="search"
                                placeholder="Buscar servidor ou tag"
                                class="min-w-0 flex-1 bg-transparent text-sm text-ink outline-none placeholder:text-soft"
                                value={query()}
                                onInput={(e) => setQuery(e.currentTarget.value)}
                            />
                        </label>
                        <Button
                            kind="outline"
                            square
                            disabled={view.loading}
                            title="Recarregar a lista"
                            onClick={() => setForce({ force: true })}
                        >
                            <Glyph svg={reload} class={`size-4 ${view.loading ? 'animate-spin' : ''}`} />
                            <span class="sr-only">Recarregar</span>
                        </Button>
                    </>
                }
            />
            {/* One scroll for the client, the pinned servers and the list: on a small window the list keeps its room. */}
            <div
                ref={keepScroll('servers')}
                class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-2 pt-2 pb-6"
            >
                <SixmClient />
                <Switch>
                    <Match when={view.state === 'errored'}>
                        <div class="flex flex-1 flex-col items-center justify-center">
                            <Placeholder
                                icon={alert}
                                title="Não foi possível carregar os servidores"
                                text={reason(view.error)}
                            />
                            <Button kind="outline" onClick={() => setForce({ force: true })}>
                                Tentar de novo
                            </Button>
                        </div>
                    </Match>
                    <Match when={!settled(view)}>
                        <Placeholder class="flex-1" icon={hourglass} title="Carregando os servidores…" />
                    </Match>
                    <Match when={settled(view)}>
                        {(v) => (
                            <>
                                <Show when={v().stale}>
                                    <Note>Sem conexão: lista guardada {ago(v().saved, Date.now() / 1000)}.</Note>
                                </Show>
                                <Show when={v().partial}>
                                    <Note>A lista completa não respondeu: mostrando só o FasterMP.</Note>
                                </Show>
                                <Show when={featured().length}>
                                    <SectionTitle>Servidores recomendados</SectionTitle>
                                    <For each={featured()}>{(f) => <Featured pinned={f} onCopy={copyJoin} />}</For>
                                </Show>
                                <div class="sticky -top-2 z-10 flex shrink-0 flex-col gap-2 bg-ground py-2">
                                    <div class="flex flex-wrap items-center justify-between gap-3">
                                        <Segmented items={segments()} active={platform()} onSelect={setPlatform} />
                                        <label for="portuguese" class="flex cursor-pointer items-center gap-2 text-sm">
                                            <Toggle
                                                id="portuguese"
                                                label="Em português"
                                                checked={portuguese()}
                                                onChange={setPortuguese}
                                            />
                                            Em português
                                        </label>
                                    </div>
                                    <div class={`grid gap-3 px-4 text-caption font-medium text-soft ${COLUMNS}`}>
                                        <span>Servidor</span>
                                        <span>Jogadores</span>
                                        <span />
                                    </div>
                                </div>
                                <Show
                                    when={list().length}
                                    fallback={
                                        <Placeholder
                                            class="flex-1"
                                            icon={search}
                                            title={
                                                filters().length
                                                    ? 'Nenhum servidor com esses filtros'
                                                    : !query()
                                                      ? 'Nenhum servidor no ar'
                                                      : featured().length
                                                        ? 'Nenhum outro servidor com essa busca'
                                                        : 'Nenhum servidor com essa busca'
                                            }
                                            text={
                                                filters().length
                                                    ? `Filtro ligado: ${filters().join(' e ')}${query() ? `, com a busca “${query()}”` : ''}.`
                                                    : undefined
                                            }
                                        />
                                    }
                                >
                                    <div class="flex shrink-0 flex-col gap-1.5">
                                        <For each={list()}>{(s) => <ServerRow server={s} onCopy={copyJoin} />}</For>
                                    </div>
                                </Show>
                                <p class="shrink-0 text-xs text-soft">
                                    {list().length} {list().length === 1 ? 'servidor' : 'servidores'} · {online()}{' '}
                                    {online() === 1 ? 'jogador' : 'jogadores'} agora · dados de{' '}
                                    {v().partial ? 'sixm-servers.vercel.app' : 'PortWatch (portwatch-vi.xyz)'}
                                </p>
                            </>
                        )}
                    </Match>
                </Switch>
            </div>
        </section>
    );
}
