import {
    createEffect,
    createMemo,
    createResource,
    createSignal,
    For,
    Match,
    on,
    onCleanup,
    Show,
    Switch
} from 'solid-js';
import { Button } from '@/components/Button';
import { FactList } from '@/components/FactList';
import { Glyph } from '@/components/Glyph';
import { Masthead } from '@/components/Masthead';
import { Meter } from '@/components/Meter';
import { Metric } from '@/components/Metric';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { Placeholder } from '@/components/Placeholder';
import { SectionTitle } from '@/components/SectionTitle';
import { Segmented } from '@/components/Segmented';
import { Tag } from '@/components/Tag';
import back from '@/icons/arrow-left.svg?raw';
import check from '@/icons/checkmark-circle-02.svg?raw';
import alert from '@/icons/circle-alert.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import lock from '@/icons/security-lock.svg?raw';
import star from '@/icons/star.svg?raw';
import toolbox from '@/icons/toolbox.svg?raw';
import { Markdown } from '@/launcher/Markdown';
import { Adopt } from '@/launcher/pages/Adopt';
import { EstimateCard, HowItRuns } from '@/launcher/pages/HowItRuns';
import { Keys } from '@/launcher/pages/Keys';
import { LaunchOptions } from '@/launcher/pages/Options';
import { PortMods } from '@/launcher/pages/PortMods';
import { BURST, features, fpsRange, HELD, scoreText, worksText } from '@/launcher/pages/Ranking';
import { Saves } from '@/launcher/pages/Saves';
import { LastExit, PortLog, Sessions } from '@/launcher/pages/Session';
import { Shaders } from '@/launcher/pages/Shaders';
import { Shortcut } from '@/launcher/pages/Shortcut';
import { SixmPort } from '@/launcher/pages/SixmPort';
import { Uninstall } from '@/launcher/pages/Uninstall';
import {
    boot,
    busy,
    cancelInstall,
    cancelling,
    catalog,
    exeChanged,
    following,
    installPort,
    installRuntimes,
    installsHere,
    labOn,
    launching,
    launchPort,
    markNotesSeen,
    PHASE,
    playing,
    progress,
    pushBanner,
    refetchCatalog,
    rollbackPort,
    runtimeIsDone,
    runtimeLog,
    runtimeProgress,
    setExeChanged,
    setNotesOpen,
    setPage,
    shownTag,
    stopPort,
    toggleFollow,
    UNKNOWN_TAG,
    uninstallPort
} from '@/launcher/store';
import type {
    Card,
    CardView,
    Issue,
    OutsideView,
    PortView,
    Resolution,
    Row,
    RuntimeStatus,
    VersionItem
} from '@/launcher/types';
import { call, open, reason, settled } from '@/lib/api';
import { day, decimal, megabytes, percent } from '@/lib/format';
import { locale, t, tn } from '@/lib/i18n';

const RUNTIMES: Record<string, string> = {
    agility: 'D3D12 Agility SDK',
    dlss: 'NVIDIA DLSS',
    streamline: 'NVIDIA Streamline',
    fsr: 'AMD FidelityFX (FSR)',
    sdl3: 'SDL3'
};

const takedownText = (down: NonNullable<Card['takedown']>) => {
    const date = down.date ? day(down.date) : null;
    if (down.dmca) return date ? t('Derrubado por DMCA em {date}', { date }) : t('Derrubado por DMCA');
    if (down.code === 404) return date ? t('Repositório removido em {date}', { date }) : t('Repositório removido');
    return date ? t('Fora do ar em {date}', { date }) : t('Fora do ar');
};

function PortWatchCard(props: { view: CardView | undefined; error: unknown; loading: boolean }) {
    return (
        <>
            <SectionTitle
                actions={
                    <Show when={labOn() && props.view?.report}>
                        {(url) => (
                            <Button
                                kind="outline"
                                title={t(
                                    'Abre a página de relato do PortWatch Lab com este port já escolhido. Você preenche e envia por lá, com a sua conta.'
                                )}
                                onClick={() => open(url())}
                            >
                                {t('Relatar no PortWatch')}
                            </Button>
                        )}
                    </Show>
                }
            >
                {t('Ficha do PortWatch')}
            </SectionTitle>
            <Switch>
                <Match when={props.error}>
                    <Note>{t('Ficha indisponível. {error}', { error: reason(props.error) })}</Note>
                </Match>
                <Match when={props.loading}>
                    <Note>{t('Carregando a ficha do PortWatch…')}</Note>
                </Match>
                <Match when={!props.view?.card}>
                    <Note>{t('O PortWatch não tem ficha deste port.')}</Note>
                </Match>
                <Match when={props.view?.card}>
                    {(card) => (
                        <div class="flex flex-col gap-4 rounded-card p-5 panel">
                            <Show when={card().takedown}>
                                {(down) => (
                                    <div class="flex items-center gap-3 rounded-field bg-bad/10 px-4 py-3 text-sm border border-bad/35">
                                        <Glyph svg={lock} class="size-5 shrink-0 text-bad" />
                                        <span class="flex-1">
                                            <b class="text-bad">{takedownText(down())}</b>
                                            <Show when={down().lastScore}>
                                                {(score) => (
                                                    <span class="text-soft">
                                                        {' '}
                                                        · {t('última nota {score}', { score: decimal(score()) })}
                                                    </span>
                                                )}
                                            </Show>
                                        </span>
                                        <Show when={down().url}>
                                            {(url) => (
                                                <Button kind="outline" onClick={() => open(url())}>
                                                    {t('Ver aviso')}
                                                </Button>
                                            )}
                                        </Show>
                                    </div>
                                )}
                            </Show>
                            <Show when={card().summary}>
                                <p class="text-sm leading-relaxed">{card().summary}</p>
                            </Show>
                            <Show when={card().highlights.length || card().blockers.length}>
                                <div class="grid grid-cols-2 gap-4 text-sm">
                                    <ul class="flex flex-col gap-2">
                                        <span class="text-caption font-medium text-soft">{t('Destaques')}</span>
                                        <For each={card().highlights}>
                                            {(h) => (
                                                <li class="flex gap-2">
                                                    <Glyph svg={check} class="mt-0.5 size-4 shrink-0 text-ok" />
                                                    {h}
                                                </li>
                                            )}
                                        </For>
                                    </ul>
                                    <ul class="flex flex-col gap-2">
                                        <span class="text-caption font-medium text-soft">{t('Bloqueios')}</span>
                                        <For each={card().blockers}>
                                            {(b) => (
                                                <li class="flex gap-2">
                                                    <Glyph svg={alert} class="mt-0.5 size-4 shrink-0 text-soft" />
                                                    {b}
                                                </li>
                                            )}
                                        </For>
                                    </ul>
                                </div>
                            </Show>
                            <FactList
                                items={[
                                    { label: t('Placa suportada'), value: card().gpu.join(' / ') || '—' },
                                    { label: t('Baseado em'), value: card().basedOn.join(', ') || '—' }
                                ]}
                            />
                            <div class="flex items-center gap-3 text-xs text-soft">
                                <span class="flex-1">
                                    {props.view?.stale
                                        ? t('Texto do PortWatch, em inglês · guardado, sem conexão.')
                                        : t('Texto do PortWatch, em inglês.')}
                                </span>
                                <Show when={card().proof}>
                                    {(proof) => (
                                        <Button kind="outline" onClick={() => open(proof().url)}>
                                            {t('Ver prova')}
                                        </Button>
                                    )}
                                </Show>
                            </div>
                        </div>
                    )}
                </Match>
            </Switch>
        </>
    );
}

function Works(props: { row: Row }) {
    return (
        <Show when={features(props.row).length}>
            <SectionTitle>{t('O que funciona')}</SectionTitle>
            <div class="grid grid-cols-2 gap-x-6 gap-y-2.5 rounded-card p-5 text-sm panel">
                <For each={features(props.row)}>
                    {(f) => (
                        <div class="flex items-center gap-3">
                            <span class="w-24 shrink-0 truncate text-soft">{f.label}</span>
                            <Meter value={f.value} class="flex-1" />
                            <span class="w-10 text-right font-semibold text-strong tabular-nums">
                                {percent(f.value)}
                            </span>
                        </div>
                    )}
                </For>
            </div>
            <Note>
                {t('Nota média dos testers por item.')}
                {fpsRange(props.row)
                    ? ` ${t('Faixa de FPS relatada: {range}.', { range: fpsRange(props.row) ?? '' })}`
                    : ''}
                {props.row.withEvidence
                    ? ` ${tn(props.row.withEvidence, '1 relato com print ou log.', '{n} relatos com print ou log.')}`
                    : ''}
            </Note>
        </Show>
    );
}

const message = (r: Resolution) => {
    switch (r.kind) {
        case 'unavailable':
            return r.reason;
        case 'noRelease':
            return t('Ainda não tem versão publicada.');
        case 'noAsset':
            return r.message;
        case 'offline':
            return r.rateLimitedUntil
                ? t('Limite de consultas do GitHub atingido. Tente de novo às {time}.', {
                      time: new Date(r.rateLimitedUntil * 1000).toLocaleTimeString(locale(), {
                          hour: '2-digit',
                          minute: '2-digit'
                      })
                  })
                : t('Sem conexão com o GitHub.');
        default:
            return '';
    }
};

function Versions(props: { view: PortView; onClose: () => void; onChoose: (tag: string) => void }) {
    const [list] = createResource(() => call<VersionItem[]>('port_versions', { id: props.view.port.id }));
    const choose = (tag: string) => {
        // Read before closing: closing ends the <Show> this dialog lives in, and its props with it.
        const pick = props.onChoose;
        props.onClose();
        // The same path as "Instalar": the page and the ranking read the new install and the pin.
        pick(tag);
    };

    return (
        <Modal
            title={t('Versões')}
            onClose={props.onClose}
            actions={
                <Button kind="outline" onClick={props.onClose}>
                    {t('Fechar')}
                </Button>
            }
        >
            <Switch>
                <Match when={list.state === 'errored'}>
                    <Placeholder
                        icon={alert}
                        title={t('Não foi possível listar as versões')}
                        text={reason(list.error)}
                    />
                </Match>
                <Match when={!settled(list)}>
                    <Placeholder icon={hourglass} title={t('Carregando versões…')} />
                </Match>
                <Match when={settled(list)?.length === 0}>
                    <Placeholder icon={alert} title={t('Nenhuma versão publicada')} />
                </Match>
                <Match when={settled(list)}>
                    {(items) => (
                        <div class="-mx-2 -mt-2 flex max-h-[45vh] flex-col gap-1.5 overflow-y-auto px-2 pt-2">
                            <For each={items()}>
                                {(item) => (
                                    <button
                                        type="button"
                                        disabled={busy() || !!playing()}
                                        class="flex h-12 shrink-0 cursor-pointer items-center gap-3 rounded-field px-4 text-left text-sm panel pressable disabled:cursor-not-allowed disabled:opacity-50"
                                        onClick={() => choose(item.tag)}
                                    >
                                        <span class="flex-1 truncate font-semibold text-strong">{item.tag}</span>
                                        <Show when={item.test}>
                                            <Tag tone="plain">{t('Teste')}</Tag>
                                        </Show>
                                        <Show when={props.view.install?.tag === item.tag}>
                                            <Tag tone="ok">{t('Instalada')}</Tag>
                                        </Show>
                                        <span class="text-xs text-soft">{day(item.published)}</span>
                                    </button>
                                )}
                            </For>
                        </div>
                    )}
                </Match>
            </Switch>
        </Modal>
    );
}

export function PortPage(props: { id: string }) {
    const row = () => settled(catalog)?.rows.find((r) => r.id === props.id);
    const outside = () => row()?.installable === false;
    const [view, { refetch }] = createResource(
        () => !outside() && props.id,
        (id) => call<PortView>('port_view', { id })
    );
    const [extra] = createResource(
        () => outside() && props.id,
        (id) => call<OutsideView>('port_outside', { id })
    );
    const [card] = createResource(
        () => props.id,
        (id) => call<CardView>('port_card', { id })
    );
    const [issues, { refetch: recheck }] = createResource(
        () => boot()?.settings.gameDir ?? '',
        () => call<Issue[]>('game_check').catch(() => [] as Issue[])
    );
    /** The game folder is gone or unusable (moved, renamed, drive out): nothing installs or plays. */
    const blocked = () =>
        (issues() ?? [])
            .filter((i) => i.blocking)
            .map((i) => i.text)
            .join(' ') || null;
    // O que impede já aparece no aviso do topo.
    const hints = () => (issues() ?? []).filter((i) => !i.blocking);
    // Back online: the version is read again by itself.
    const online = () => {
        refetch();
        recheck();
    };
    window.addEventListener('online', online);
    onCleanup(() => window.removeEventListener('online', online));
    const [versions, setVersions] = createSignal(false);
    const [tab, setTab] = createSignal<'info' | 'runs' | 'mods' | 'saves' | 'tune' | 'sessions'>('info');
    // Mods, saves, ajustes e sessões só existem com o port instalado.
    const own = () => settled(view)?.installedPresent;
    createEffect(() => {
        if (!own() && tab() !== 'runs') setTab('info');
    });
    // Atualizado ou desinstalado por fora (atualização automática, aviso): a página lê a versão de novo.
    const installedTag = createMemo(() => installsHere()[props.id]?.tag);
    createEffect(on(installedTag, () => refetch(), { defer: true }));
    // Installed in the game folder in use: installs of another folder do not open from here.
    const installed = () => !!installsHere()[props.id];
    const run = async (tag: string | null = null) => {
        await installPort(props.id, tag);
        refetch();
        refetchCatalog();
    };
    const repair = async () => {
        await installPort(props.id, null, true);
        refetch();
    };
    const rollback = async () => {
        await rollbackPort(props.id);
        refetch();
        refetchCatalog();
    };
    const uninstall = async () => {
        await uninstallPort(props.id);
        refetch();
    };

    const info = () => (
        <>
            <Show when={row()}>
                {(r) => (
                    <dl class="grid shrink-0 grid-cols-4 gap-3">
                        <Metric label={t('Nota')} value={scoreText(r())} />
                        <Metric label={t('FPS na sua placa')} value={decimal(r().fpsMine)} />
                        <Metric label={t('Funciona')} value={worksText(r())} />
                        <Metric label={t('Quedas por hora')} value={decimal(r().crashesPerHour, 2)} />
                    </dl>
                )}
            </Show>
            <Show when={labOn()}>
                <EstimateCard id={props.id} />
            </Show>
            <PortWatchCard
                view={settled(card)}
                error={card.state === 'errored' ? card.error : null}
                loading={!settled(card) && card.state !== 'errored'}
            />
            <Show when={row()}>{(r) => <Works row={r()} />}</Show>
        </>
    );

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <div class="flex shrink-0 flex-col gap-4">
                <Masthead class="-mx-gutter px-gutter [--line-from:-15rem]">
                    <button
                        type="button"
                        aria-label={t('Voltar')}
                        class="grid size-10 place-items-center rounded-field panel pressable"
                        onClick={() => setPage({ name: 'ranking' })}
                    >
                        <Glyph svg={back} class="size-5" />
                    </button>
                    <div class="flex min-w-0 flex-1 flex-col gap-1.5">
                        <h1 class="truncate text-3xl leading-none heading  text-strong ">
                            {settled(view)?.port.name ?? row()?.name ?? props.id}
                        </h1>
                        <div class="flex min-w-0 items-center gap-2">
                            <Show when={settled(card)?.card?.takedown?.dmca}>
                                <Tag
                                    tone="bad"
                                    title={t('O repositório foi derrubado por um aviso de DMCA no GitHub.')}
                                >
                                    {t('Derrubado por DMCA')}
                                </Tag>
                            </Show>
                            <Show when={row()?.held}>
                                <Tag tone="plain" title={t(HELD)}>
                                    {t('Em revisão')}
                                </Tag>
                            </Show>
                            <Show when={row()?.burst}>
                                <Tag tone="bad" title={t(BURST)}>
                                    {t('Nota sob suspeita')}
                                </Tag>
                            </Show>
                            <Show when={settled(view)?.port.repo ?? settled(extra)?.repo}>
                                {(repo) => (
                                    <button
                                        type="button"
                                        class="w-fit cursor-pointer truncate text-sm font-medium text-soft hover:text-ink"
                                        onClick={() => open(`https://github.com/${repo()}`)}
                                    >
                                        github.com/{repo()}
                                    </button>
                                )}
                            </Show>
                        </div>
                    </div>
                    <Follow id={props.id} outside={outside()} />
                    <Show when={settled(view)}>
                        {(v) => (
                            <Actions
                                view={v()}
                                run={run}
                                rollback={rollback}
                                repair={repair}
                                blocked={blocked()}
                                onVersions={() => setVersions(true)}
                            />
                        )}
                    </Show>
                </Masthead>
                <Show when={labOn() || own()}>
                    <Segmented
                        items={[
                            { value: 'info', label: t('Visão geral') },
                            ...(labOn() ? [{ value: 'runs' as const, label: t('Como roda') }] : []),
                            ...(own()
                                ? [
                                      { value: 'mods' as const, label: t('Mods') },
                                      { value: 'saves' as const, label: t('Saves') },
                                      { value: 'tune' as const, label: t('Ajustes') },
                                      { value: 'sessions' as const, label: t('Sessões') }
                                  ]
                                : [])
                        ]}
                        active={tab()}
                        onSelect={setTab}
                    />
                </Show>
            </div>
            <Installing id={props.id} />
            <Switch>
                <Match when={labOn() && tab() === 'runs'}>
                    <div class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col overflow-y-auto px-2 pt-2 pb-6">
                        <HowItRuns id={props.id} />
                    </div>
                </Match>
                <Match when={outside()}>
                    <div class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-2 pt-2 pb-6">
                        <div class="flex shrink-0 items-center gap-3 rounded-card p-4 text-sm panel">
                            <Glyph
                                svg={lock}
                                class={`size-5 shrink-0 ${settled(extra)?.unavailable ? 'text-bad' : 'text-soft'}`}
                            />
                            <span class="flex flex-1 flex-col gap-0.5">
                                <Show when={settled(extra)?.unavailable}>
                                    {(why) => <b class="text-bad">{why()}</b>}
                                </Show>
                                {t('Este port ainda não está na lista do launcher.')}
                            </span>
                            <Button kind="outline" onClick={() => open(`https://portwatch-vi.xyz/#${props.id}`)}>
                                {t('Ver no PortWatch')}
                            </Button>
                        </div>
                        {info()}
                    </div>
                </Match>
                <Match when={view.state === 'errored'}>
                    <div class="flex flex-1 flex-col items-center justify-center gap-3">
                        <Placeholder
                            icon={alert}
                            title={t('Não foi possível abrir este port')}
                            text={reason(view.error)}
                        />
                        <div class="flex gap-3">
                            <Button kind="outline" onClick={() => refetch()}>
                                {t('Tentar de novo')}
                            </Button>
                            <Show when={installed()}>
                                <Button
                                    disabled={busy() || !!playing() || !!blocked()}
                                    onClick={async () => {
                                        const changed = await launchPort(props.id);
                                        if (changed)
                                            pushBanner({ id: `launch:${props.id}`, tone: 'danger', text: changed });
                                    }}
                                >
                                    {launching() === props.id ? t('Abrindo…') : t('Jogar')}
                                </Button>
                            </Show>
                        </div>
                    </div>
                </Match>
                <Match when={!settled(view)}>
                    <Placeholder class="flex-1" icon={hourglass} title={t('Conferindo a versão no GitHub…')} />
                </Match>
                <Match when={own() && tab() !== 'info' && settled(view)}>
                    {(v) => (
                        <div class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-2 pt-2 pb-6">
                            <Switch>
                                <Match when={tab() === 'mods'}>
                                    <PortMods id={props.id} name={v().port.name} onRepair={repair} />
                                    <SixmPort port={v().port} tag={v().install?.tag ?? ''} />
                                </Match>
                                <Match when={tab() === 'saves'}>
                                    <Saves id={props.id} name={v().port.name} />
                                </Match>
                                <Match when={tab() === 'tune'}>
                                    <LaunchOptions id={props.id} />
                                    <Keys id={props.id} />
                                    <Shaders id={props.id} name={v().port.name} tag={v().install?.tag ?? ''} />
                                    <Shortcut id={props.id} name={v().port.name} />
                                    <Uninstall
                                        id={props.id}
                                        name={v().port.name}
                                        disabled={busy() || !!playing() || !!blocked()}
                                        onConfirm={uninstall}
                                    />
                                </Match>
                                <Match when={tab() === 'sessions'}>
                                    <Sessions id={props.id} />
                                    <PortLog id={props.id} />
                                </Match>
                            </Switch>
                        </div>
                    )}
                </Match>
                <Match when={settled(view)}>
                    {(v) => (
                        <div class="-mx-2 -mt-2 flex min-h-0 flex-1 gap-6 overflow-y-auto px-2 pt-2 pb-6">
                            <div class="flex min-w-0 flex-1 flex-col gap-5">
                                {/* O que impede de instalar ou jogar vem antes dos números. */}
                                <Show when={boot() && !boot()?.settings.gameDir}>
                                    <div class="flex items-center gap-3 rounded-card p-4 text-sm panel">
                                        <Glyph svg={alert} class="size-5 shrink-0 text-soft" />
                                        <span class="flex-1">{t('Escolha a pasta do jogo para instalar.')}</span>
                                        <Button kind="outline" onClick={() => setPage({ name: 'settings' })}>
                                            {t('Configurações')}
                                        </Button>
                                    </div>
                                </Show>
                                <Show when={blocked()}>
                                    {(why) => (
                                        <div class="flex items-center gap-3 rounded-card p-4 text-sm panel">
                                            <Glyph svg={alert} class="size-5 shrink-0 text-bad" />
                                            <span class="flex-1">
                                                {why()} {t('Instalar e Jogar ficam parados até a pasta voltar.')}
                                            </span>
                                            <Button kind="outline" onClick={() => setPage({ name: 'settings' })}>
                                                {t('Escolher a pasta')}
                                            </Button>
                                        </div>
                                    )}
                                </Show>
                                <Show when={v().resolution.kind !== 'ready'}>
                                    <div class="flex items-center gap-3 rounded-card p-4 text-sm panel">
                                        <Glyph svg={lock} class="size-5 shrink-0 text-bad" />
                                        <span class="flex-1">{message(v().resolution)}</span>
                                        <Show
                                            when={v().resolution.kind === 'offline'}
                                            fallback={
                                                <Button
                                                    kind="outline"
                                                    onClick={() => open(`https://portwatch-vi.xyz/#${v().port.id}`)}
                                                >
                                                    PortWatch
                                                </Button>
                                            }
                                        >
                                            <Button kind="outline" onClick={online}>
                                                {t('Tentar de novo')}
                                            </Button>
                                        </Show>
                                    </div>
                                </Show>
                                <Show when={hints().length}>
                                    <SectionTitle>{t('Pasta do jogo')}</SectionTitle>
                                    <div class="flex flex-col gap-1.5">
                                        <For each={hints()}>
                                            {(issue) => (
                                                <div class="flex items-start gap-2 rounded-field px-4 py-3 text-sm panel">
                                                    <Glyph
                                                        svg={alert}
                                                        class={`size-4 shrink-0 ${issue.blocking ? 'text-bad' : 'text-soft'}`}
                                                    />
                                                    <span>{issue.text}</span>
                                                </div>
                                            )}
                                        </For>
                                    </div>
                                </Show>
                                <NewVersion id={props.id} />
                                <LastExit id={props.id} />
                                <Show when={lacking(v())}>
                                    <Note>
                                        {t(
                                            'Falta algo que este port precisa para abrir. Instale abaixo antes de jogar.'
                                        )}
                                    </Note>
                                    <Runtimes view={v()} onDone={refetch} />
                                </Show>
                                {info()}
                                <SectionTitle>{t('Versão')}</SectionTitle>
                                <Show
                                    keyed
                                    when={v().resolution.kind === 'ready' && v().resolution}
                                    fallback={
                                        <Show when={v().installedPresent && v().install}>
                                            {(i) => (
                                                <FactList
                                                    items={[{ label: t('Instalada'), value: shownTag(i().tag) }]}
                                                />
                                            )}
                                        </Show>
                                    }
                                >
                                    {(r) => {
                                        // Keyed: a refetch (install, update, "voltar") brings a new object and
                                        // the block is drawn again with it.
                                        const ready = r as Extract<Resolution, { kind: 'ready' }>;
                                        return (
                                            <>
                                                <FactList
                                                    items={[
                                                        { label: t('Disponível'), value: ready.tag },
                                                        { label: t('Publicada em'), value: day(ready.published) },
                                                        { label: t('Arquivo'), value: ready.asset.name },
                                                        {
                                                            label: t('Tamanho'),
                                                            value: ready.asset.size ? megabytes(ready.asset.size) : '—'
                                                        },
                                                        {
                                                            label: t('Conferência'),
                                                            value: ready.asset.sha256
                                                                ? t('SHA-256 publicado')
                                                                : t('Não verificado')
                                                        },
                                                        {
                                                            label: t('Instalada'),
                                                            value: v().installedPresent
                                                                ? shownTag(v().install?.tag ?? '—')
                                                                : t('Não')
                                                        }
                                                    ]}
                                                />
                                                <Show when={ready.skipped}>
                                                    {(tag) => (
                                                        <Note>
                                                            {t(
                                                                'A {tag} não tem o pacote que o launcher procura (o autor mudou o nome do arquivo); esta é a mais nova que tem.',
                                                                { tag: tag() }
                                                            )}
                                                        </Note>
                                                    )}
                                                </Show>
                                            </>
                                        );
                                    }}
                                </Show>
                                <Show when={v().pinned}>
                                    {(tag) => (
                                        <Note>
                                            {t('Fixado na {tag}. Para voltar à mais recente: Versões.', {
                                                tag: shownTag(tag())
                                            })}
                                        </Note>
                                    )}
                                </Show>
                                <Show
                                    when={v().resolution.kind === 'ready' && (v().resolution as { test: boolean }).test}
                                >
                                    <Note>{t('Versão de teste: não é instalada nem atualizada sozinha.')}</Note>
                                </Show>
                                <Show when={v().port.note}>
                                    <Note>{t(v().port.note ?? '')}</Note>
                                </Show>
                                <Show when={!lacking(v())}>
                                    <Runtimes view={v()} onDone={refetch} />
                                </Show>
                            </div>
                            <aside class="flex w-[24rem] shrink-0 flex-col gap-3 rounded-card p-5 panel">
                                <SectionTitle>{t('Notas da versão')}</SectionTitle>
                                <Show
                                    when={
                                        v().resolution.kind === 'ready' &&
                                        (v().resolution as { notes: string | null }).notes
                                    }
                                    fallback={
                                        <p class="text-sm text-soft">
                                            {v().resolution.kind === 'ready'
                                                ? t('O autor não escreveu notas para esta versão.')
                                                : t(
                                                      'Sem notas: ainda não há versão publicada que o launcher possa instalar.'
                                                  )}
                                        </p>
                                    }
                                >
                                    {(notes) => (
                                        <div class="min-h-0 flex-1 overflow-y-auto fade-tail">
                                            <Markdown text={notes()} />
                                        </div>
                                    )}
                                </Show>
                            </aside>
                        </div>
                    )}
                </Match>
            </Switch>
            <Show when={versions() && settled(view)}>
                {(v) => <Versions view={v()} onClose={() => setVersions(false)} onChoose={(tag) => run(tag)} />}
            </Show>
        </section>
    );
}

/** Download or install in progress: the same card over any tab. */
function Installing(props: { id: string }) {
    return (
        <Show when={progress()[props.id]}>
            {(p) => (
                <div class="flex flex-col gap-2 rounded-card p-4 panel">
                    <div class="flex justify-between text-sm">
                        <span class="font-semibold text-strong">{t(PHASE[p().phase])}</span>
                        <Show when={p().done > 0}>
                            <span class="text-soft tabular-nums">
                                <Show when={p().total} fallback={megabytes(p().done)}>
                                    {(total) =>
                                        t('{done} de {total}', {
                                            done: megabytes(p().done),
                                            total: megabytes(total())
                                        })
                                    }
                                </Show>
                            </span>
                        </Show>
                    </div>
                    <Meter
                        value={p().total ? p().done / (p().total ?? 1) : p().phase === 'baixando' ? 0.05 : 1}
                        class={p().total ? '' : 'animate-pulse'}
                    />
                    <Show when={p().phase === 'baixando'}>
                        <Button
                            kind="outline"
                            class="self-end"
                            disabled={cancelling() === props.id}
                            onClick={() => cancelInstall(props.id)}
                        >
                            {cancelling() === props.id ? t('Cancelando…') : t('Cancelar')}
                        </Button>
                    </Show>
                </div>
            )}
        </Show>
    );
}

/** Quiet notice after an update, until the notes are opened or dismissed. */
function NewVersion(props: { id: string }) {
    const notes = () => {
        const n = boot()?.settings.updateNotes[props.id];
        return n && n.tag === installsHere()[props.id]?.tag ? n : null;
    };
    return (
        <Show when={notes()}>
            {(n) => (
                <div class="flex shrink-0 items-center gap-3 rounded-card p-4 text-sm panel">
                    <Glyph svg={check} class="size-5 shrink-0 text-ok" />
                    <span class="flex-1">{t('Atualizado para {tag}.', { tag: shownTag(n().tag) })}</span>
                    <Button kind="outline" onClick={() => setNotesOpen([props.id])}>
                        {t('O que mudou')}
                    </Button>
                    <Button kind="outline" onClick={() => markNotesSeen([props.id])}>
                        {t('Dispensar')}
                    </Button>
                </div>
            )}
        </Show>
    );
}

/** Installed and still without a runtime the launcher installs: the port would not open. */
const lacking = (view: PortView) =>
    view.installedPresent && view.runtimes.some((rt) => rt.auto && rt.applies && rt.present === false);

function runtimeState(port: string, rt: RuntimeStatus) {
    const p = runtimeProgress();
    if (p?.id === port && p.name === rt.name) {
        if (p.done)
            return p.total
                ? t('Baixando {done} de {total}', { done: megabytes(p.done), total: megabytes(p.total) })
                : t('Baixando {done}', { done: megabytes(p.done) });
        return rt.winget ? t('Instalando pelo winget…') : t('Baixando…');
    }
    if (runtimeIsDone(port, rt.name)) return t('Instalado');
    if (!rt.applies) return t('Só para placas NVIDIA');
    if (rt.present === null) return t('Instale o port para conferir');
    if (rt.present) return rt.auto ? t('Instalado') : t('Encontrado');
    return rt.auto ? t('Falta') : t('Não encontrado');
}

function Runtimes(props: { view: PortView; onDone: () => void }) {
    const id = () => props.view.port.id;
    const missing = () => props.view.runtimes.filter((rt) => rt.auto && rt.applies && rt.present === false);
    const manual = () => props.view.runtimes.some((rt) => !rt.auto && rt.applies && rt.present === false);
    const locked = () => busy() || !!playing();
    const log = () => (runtimeLog()?.id === id() ? (runtimeLog()?.lines ?? []) : []);
    const run = async (name?: string) => {
        await installRuntimes(id(), name);
        props.onDone();
    };

    return (
        <>
            <SectionTitle
                icon={toolbox}
                actions={
                    <Show when={missing().length > 1}>
                        <Button kind="outline" disabled={locked()} onClick={() => run()}>
                            {runtimeProgress()?.id === id() && !runtimeProgress()?.name
                                ? t('Instalando…')
                                : t('Instalar todos')}
                        </Button>
                    </Show>
                }
            >
                {t('Runtimes')}
            </SectionTitle>
            <Show when={props.view.runtimes.length} fallback={<Note>{t('O autor não documenta runtimes.')}</Note>}>
                <div class="flex flex-col gap-1.5">
                    <For each={props.view.runtimes}>
                        {(rt) => (
                            <div
                                class="flex h-12 shrink-0 items-center gap-3 rounded-field px-4 text-sm panel"
                                classList={{ 'opacity-50': !rt.applies }}
                            >
                                <Show when={rt.present} fallback={<Glyph svg={alert} class="size-4 text-soft" />}>
                                    <Glyph svg={check} class="size-4 text-ok" />
                                </Show>
                                <span class="min-w-0 flex-1 truncate">
                                    {rt.label ?? RUNTIMES[rt.name.split('@')[0]] ?? rt.name}
                                    <Show when={rt.source}>
                                        <span class="ml-2 text-xs text-soft">
                                            {t('fonte oficial: {source}', { source: rt.source ?? '' })}
                                            {rt.winget ? ' (winget)' : ''}
                                        </span>
                                    </Show>
                                </span>
                                <span class="text-xs text-soft tabular-nums">{runtimeState(id(), rt)}</span>
                                <Show
                                    when={
                                        rt.auto && rt.applies && rt.present === false && !runtimeIsDone(id(), rt.name)
                                    }
                                >
                                    <Button kind="outline" disabled={locked()} onClick={() => run(rt.name)}>
                                        {t('Instalar')}
                                    </Button>
                                </Show>
                            </div>
                        )}
                    </For>
                </div>
            </Show>
            <Show when={log().length}>
                <pre class="max-h-32 shrink-0 overflow-y-auto whitespace-pre-wrap well rounded-field p-3 font-mono text-xs text-soft">
                    {log().slice(-4).join('\n')}
                </pre>
            </Show>
            <Show when={manual()}>
                <Note>
                    {t(
                        'O autor não diz a versão ou a pasta destes runtimes. Eles vêm no pacote do port ou estão no README dele.'
                    )}
                </Note>
            </Show>
        </>
    );
}

function Follow(props: { id: string; outside: boolean }) {
    const on = () => following().includes(props.id);
    const [saving, setSaving] = createSignal(false);
    return (
        <Button
            kind="outline"
            class="shrink-0"
            disabled={saving()}
            title={
                on()
                    ? t('Você segue este port. Clique para parar de seguir.')
                    : props.outside
                      ? t(
                            'Fica na aba Seguindo do Ranking. O aviso de versão nova vale quando ele entrar na lista do launcher.'
                        )
                      : t('Avisa aqui (e no Windows, com o launcher aberto) quando sair versão nova.')
            }
            onClick={() => {
                setSaving(true);
                toggleFollow(props.id).finally(() => setSaving(false));
            }}
        >
            <Glyph svg={star} class={`size-4 ${on() ? 'text-flame [&_path]:fill-current' : ''}`} />
            {on() ? t('Seguindo') : t('Seguir')}
        </Button>
    );
}

function Actions(props: {
    view: PortView;
    run: (tag?: string | null) => void;
    rollback: () => void;
    repair: () => void;
    /** Why nothing can install or play now (game folder gone); null when all is fine. */
    blocked: string | null;
    onVersions: () => void;
}) {
    const id = () => props.view.port.id;
    const r = () => props.view.resolution;
    const ready = () => (r().kind === 'ready' ? (r() as Extract<Resolution, { kind: 'ready' }>) : null);
    const installed = () => props.view.installedPresent;
    const unknown = () => installed() && props.view.install?.tag === UNKNOWN_TAG;
    const outdated = () =>
        installed() && !unknown() && ready() && !props.view.pinned && ready()?.tag !== props.view.install?.tag;
    const disabled = () => busy() || !!playing() || !!props.blocked;
    const noGame = () => !boot()?.settings.gameDir;
    const [changed, setChanged] = createSignal<string | null>(null);
    let cleanPlay = false;
    createEffect(() => {
        const asked = exeChanged();
        if (asked?.id !== id()) return;
        cleanPlay = asked.noMods;
        setChanged(asked.text);
        setExeChanged(null);
    });
    const [stopping, setStopping] = createSignal(false);
    const [ending, setEnding] = createSignal(false);
    const play = async (force = false) => {
        setChanged(null);
        setChanged(await launchPort(id(), force, cleanPlay));
    };

    return (
        <div class="flex max-w-[65%] flex-wrap items-center justify-end gap-3">
            <Show when={(props.view.rollback || props.view.install?.previous) && installed()}>
                <Button
                    kind="outline"
                    disabled={disabled()}
                    title={
                        props.view.rollback
                            ? props.view.rollback === UNKNOWN_TAG
                                ? t('Volta para a versão que você já tinha, guardada no PC: sem baixar de novo.')
                                : t('Volta para a {tag}, guardada no PC: sem baixar de novo.', {
                                      tag: props.view.rollback
                                  })
                            : t('Baixa de novo a {tag}.', { tag: props.view.install?.previous ?? '' })
                    }
                    onClick={() => (props.view.rollback ? props.rollback() : props.run(props.view.install?.previous))}
                >
                    {t('Voltar para a anterior')}
                </Button>
            </Show>
            <Show when={props.view.pinned}>
                <Button
                    kind="outline"
                    disabled={disabled()}
                    onClick={() =>
                        call('unpin', { id: id() })
                            .then(() => props.run(null))
                            .catch((error) =>
                                pushBanner({ id: `port-result:${id()}`, tone: 'danger', text: reason(error) })
                            )
                    }
                >
                    {t('Voltar à mais recente')}
                </Button>
            </Show>
            <Button
                kind="outline"
                disabled={r().kind === 'unavailable' || r().kind === 'offline' || disabled()}
                onClick={props.onVersions}
            >
                {t('Versões')}
            </Button>
            <Show when={unknown() && playing() !== id()}>
                <Button
                    kind="outline"
                    disabled={disabled() || !ready()}
                    title={t('Baixa a versão oficial. A pasta que você tem fica guardada para voltar.')}
                    onClick={() => props.run(null)}
                >
                    {t('Instalar a oficial')}
                </Button>
            </Show>
            <Show when={!installed() && props.view.port.exe.length}>
                <Adopt id={id()} name={props.view.port.name} disabled={disabled() || noGame()} />
            </Show>
            <Show when={outdated() && playing() !== id()}>
                <Button kind="outline" disabled={disabled()} onClick={() => props.run(null)}>
                    {t('Atualizar')}
                </Button>
            </Show>
            <Switch>
                <Match when={playing() === id()}>
                    <Button kind="danger" disabled={ending()} onClick={() => setStopping(true)}>
                        {ending() ? t('Encerrando…') : t('Encerrar')}
                    </Button>
                </Match>
                <Match when={installed()}>
                    <Button
                        disabled={disabled()}
                        title={props.blocked ?? undefined}
                        onClick={() => {
                            cleanPlay = false;
                            play();
                        }}
                    >
                        {launching() === id() ? t('Abrindo…') : t('Jogar')}
                    </Button>
                </Match>
                <Match when={true}>
                    <Button
                        disabled={disabled() || !ready() || noGame()}
                        title={noGame() ? t('Escolha a pasta do jogo em Configurações.') : (props.blocked ?? undefined)}
                        onClick={() => props.run(null)}
                    >
                        {t('Instalar')}
                    </Button>
                </Match>
            </Switch>
            <Show when={changed()}>
                {(text) => (
                    <Modal
                        title={t('Executável alterado')}
                        onClose={() => setChanged(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => play(true)}>
                                    {t('Abrir mesmo assim')}
                                </Button>
                                <Button
                                    onClick={() => {
                                        setChanged(null);
                                        props.repair();
                                    }}
                                >
                                    {t('Reparar')}
                                </Button>
                            </>
                        }
                    >
                        <p>{text()}</p>
                        <p>
                            {unknown()
                                ? t(
                                      'Reparar baixa a versão oficial e confere o SHA-256. A pasta de agora fica guardada.'
                                  )
                                : t('Reparar baixa a mesma versão ({tag}) e confere o SHA-256.', {
                                      tag: props.view.install?.tag ?? ''
                                  })}
                        </p>
                    </Modal>
                )}
            </Show>
            <Show when={stopping()}>
                <Modal
                    title={t('Encerrar o jogo?')}
                    onClose={() => setStopping(false)}
                    actions={
                        <>
                            <Button kind="outline" onClick={() => setStopping(false)}>
                                {t('Cancelar')}
                            </Button>
                            <Button
                                kind="danger"
                                onClick={() => {
                                    setStopping(false);
                                    setEnding(true);
                                    stopPort().finally(() => setEnding(false));
                                }}
                            >
                                {t('Encerrar')}
                            </Button>
                        </>
                    }
                >
                    <p>
                        {t(
                            'Fecha o port, o jogo e tudo o que eles abriram. O que não foi salvo no jogo se perde. Use só se o jogo travou ou não fecha.'
                        )}
                    </p>
                </Modal>
            </Show>
        </div>
    );
}
