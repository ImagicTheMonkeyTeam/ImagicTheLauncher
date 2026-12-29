import { createMemo, createResource, createSignal, For, Match, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { PageHeader } from '@/components/PageHeader';
import { Placeholder } from '@/components/Placeholder';
import { Segmented } from '@/components/Segmented';
import { Tag } from '@/components/Tag';
import alert from '@/icons/circle-alert.svg?raw';
import favourite from '@/icons/heart.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import pkg from '@/icons/package.svg?raw';
import reload from '@/icons/refresh-cw.svg?raw';
import star from '@/icons/star.svg?raw';
import { compatText, compatTone } from '@/launcher/compat';
import { LabCredit } from '@/launcher/LabCredit';
import { InstallFromFile, LocalMods } from '@/launcher/pages/LocalMod';
import { busy as anyBusy, boot, LAB_SITE, labOn, playing, portName, pushBanner } from '@/launcher/store';
import type { Mod, ModPreview, ModRelease, ModsView } from '@/launcher/types';
import { call, open, reason, settled } from '@/lib/api';
import { day } from '@/lib/format';
import { keepScroll } from '@/lib/hooks';
import { Rich, t } from '@/lib/i18n';

const CATEGORIES = [
    { value: 'all', label: /* t */ 'Todos' },
    { value: 'fun', label: /* t */ 'Diversão' },
    { value: 'menus', label: /* t */ 'Menus' },
    { value: 'launchers', label: /* t */ 'Launchers' },
    { value: 'multiplayer', label: /* t */ 'Multiplayer' },
    { value: 'hooks', label: /* t */ 'Hooks' },
    { value: 'fixes', label: /* t */ 'Correções' },
    { value: 'graphics', label: /* t */ 'Gráficos' },
    { value: 'other', label: /* t */ 'Outros' }
];

// Kept across pages: opening a port and coming back keeps the category and the target port.
const [category, setCategory] = createSignal('all');
const [target, setTarget] = createSignal<string | null>(null);

export function Mods() {
    const [force, setForce] = createSignal({ force: false });
    const [view] = createResource(force, (r) => call<ModsView>('mods_load', r));
    const [releases] = createResource(labOn, () => call<Record<string, ModRelease[]> | null>('lab_mods'));
    const [busy, setBusy] = createSignal<{ id: string; remove: boolean } | null>(null);
    const [asking, setAsking] = createSignal(false);
    const [preview, setPreview] = createSignal<{ mod: Mod; data: ModPreview } | null>(null);
    const [removing, setRemoving] = createSignal<Mod | null>(null);

    const ports = () => settled(view)?.ports ?? [];
    const port = () => {
        const list = ports();
        const chosen = target() ?? boot()?.settings.selected;
        return list.find((p) => p.id === chosen)?.id ?? list[0]?.id ?? null;
    };
    // A mod the target port cannot load (an .asi for Yotikz) is not offered for it.
    const fits = (mod: Mod) => ports().some((p) => p.id === port() && p.fits.includes(mod.id));
    const list = createMemo(() => {
        const mods = settled(view)?.mods ?? [];
        return category() === 'all' ? mods : mods.filter((m) => m.categories.includes(category()));
    });

    const ask = async (mod: Mod) => {
        const p = port();
        if (!p) return;
        setAsking(true);
        try {
            setPreview({ mod, data: await call<ModPreview>('mod_preview', { id: mod.id, port: p }) });
        } catch (error) {
            pushBanner({ id: `mod-err:${mod.id}`, tone: 'danger', text: `${mod.name}: ${reason(error)}` });
        } finally {
            setAsking(false);
        }
    };

    const act = async (mod: Mod, remove: boolean) => {
        const p = port();
        if (!p) return;
        setBusy({ id: mod.id, remove });
        try {
            await call(remove ? 'mod_remove' : 'mod_install', { id: mod.id, port: p });
            pushBanner({
                id: `mod:${mod.id}`,
                tone: 'success',
                text: remove ? t('{name} removido.', { name: mod.name }) : t('{name} instalado.', { name: mod.name })
            });
            setForce({ force: false });
        } catch (error) {
            pushBanner({ id: `mod-err:${mod.id}`, tone: 'danger', text: `${mod.name}: ${error}` });
        } finally {
            setBusy(null);
        }
    };

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader
                icon={pkg}
                title={t('Mods')}
                subtitle={t('Mods do PortWatch, baixados da release oficial do autor')}
                actions={
                    <div class="flex gap-3">
                        <InstallFromFile onDone={() => setForce({ force: false })} />
                        <Button
                            kind="outline"
                            square
                            disabled={view.loading}
                            title={t('Recarregar os mods')}
                            onClick={() => setForce({ force: true })}
                        >
                            <Glyph svg={reload} class={`size-4 ${view.loading ? 'animate-spin' : ''}`} />
                            <span class="sr-only">{t('Recarregar')}</span>
                        </Button>
                    </div>
                }
            />
            <Switch>
                <Match when={view.state === 'errored'}>
                    <div class="flex flex-1 flex-col items-center justify-center">
                        <Placeholder
                            icon={alert}
                            title={t('Não foi possível carregar os mods')}
                            text={reason(view.error)}
                        />
                        <Button kind="outline" onClick={() => setForce({ force: true })}>
                            {t('Tentar de novo')}
                        </Button>
                    </div>
                </Match>
                <Match when={!settled(view)}>
                    <Placeholder class="flex-1" icon={hourglass} title={t('Carregando os mods…')} />
                </Match>
                <Match when={settled(view)}>
                    {(v) => (
                        <>
                            <div class="flex shrink-0 flex-wrap items-center justify-between gap-3">
                                <Segmented
                                    items={CATEGORIES.map((c) => ({ value: c.value, label: t(c.label) }))}
                                    active={category()}
                                    onSelect={setCategory}
                                />
                                <Show
                                    when={ports().length > 1}
                                    fallback={
                                        <span class="text-xs text-soft">
                                            {port()
                                                ? t('Instala no {name}', { name: ports()[0].name })
                                                : t('Instale um port com pasta de mods para instalar mods por aqui')}
                                        </span>
                                    }
                                >
                                    <Segmented
                                        items={ports().map((p) => ({ value: p.id, label: p.name }))}
                                        active={port() ?? ''}
                                        onSelect={setTarget}
                                    />
                                </Show>
                            </div>
                            <Show when={v().stale}>
                                <Note>
                                    {t('Dados de {date}, sem conexão.', {
                                        date: day(new Date(v().saved * 1000).toISOString())
                                    })}
                                </Note>
                            </Show>
                            <Show
                                when={list().length}
                                fallback={
                                    <Placeholder class="flex-1" icon={pkg} title={t('Nenhum mod nesta categoria')} />
                                }
                            >
                                <div
                                    ref={keepScroll('mods')}
                                    class="-mx-2 -mt-2 grid min-h-0 flex-1 auto-rows-min grid-cols-2 gap-3 overflow-y-auto px-2 pt-2 pb-6"
                                >
                                    <Show when={category() === 'all' && port()}>
                                        {(p) => (
                                            <LocalMods
                                                view={v()}
                                                port={p()}
                                                onDone={() => setForce({ force: false })}
                                            />
                                        )}
                                    </Show>
                                    <For each={list()}>
                                        {(mod) => (
                                            <ModCard
                                                mod={mod}
                                                view={v()}
                                                releases={settled(releases)?.[mod.id] ?? []}
                                                port={port()}
                                                fits={fits(mod)}
                                                busy={busy()?.id === mod.id ? busy() : null}
                                                locked={!!busy() || asking() || !!playing() || anyBusy()}
                                                onAct={(remove) => (remove ? setRemoving(mod) : ask(mod))}
                                            />
                                        )}
                                    </For>
                                </div>
                            </Show>
                            <footer class="flex shrink-0 items-center gap-4 text-xs text-soft">
                                <span class="flex-1">
                                    {t('Atualizado em {date} · {n} mods', {
                                        date: day(v().updated),
                                        n: v().mods.length
                                    })}
                                    {releases.error ? ` · ${t('versões indisponíveis agora')}` : ''}
                                </span>
                                <LabCredit href={`${LAB_SITE}mods/`} />
                            </footer>
                        </>
                    )}
                </Match>
            </Switch>
            <Show when={removing()}>
                {(mod) => (
                    <Modal
                        title={t('Remover {name}?', { name: mod().name })}
                        onClose={() => setRemoving(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => setRemoving(null)}>
                                    {t('Cancelar')}
                                </Button>
                                <Button
                                    kind="danger"
                                    onClick={() => {
                                        // Read before closing: closing ends the <Show> that holds mod().
                                        const m = mod();
                                        setRemoving(null);
                                        act(m, true);
                                    }}
                                >
                                    {t('Remover')}
                                </Button>
                            </>
                        }
                    >
                        <p>
                            {t('O arquivo do mod sai da pasta de mods do {name}. Dá para instalar de novo depois.', {
                                name: portName(port() ?? '')
                            })}
                        </p>
                    </Modal>
                )}
            </Show>
            <Show when={preview()}>
                {(p) => (
                    <Modal
                        title={t('Instalar {name}', { name: p().mod.name })}
                        onClose={() => setPreview(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => setPreview(null)}>
                                    {t('Cancelar')}
                                </Button>
                                <Button
                                    kind={p().data.compat.verdict === 'broken' ? 'danger' : 'solid'}
                                    onClick={() => {
                                        // Read before closing: closing ends the <Show> that holds p().
                                        const mod = p().mod;
                                        setPreview(null);
                                        act(mod, false);
                                    }}
                                >
                                    {p().data.compat.verdict === 'works' ? t('Instalar') : t('Instalar mesmo assim')}
                                </Button>
                            </>
                        }
                    >
                        <p class={compatTone(p().data.compat)}>
                            {compatText(p().data.compat, portName(p().data.compat.port))}
                        </p>
                        <div class="flex flex-col gap-1">
                            <span>{t('Arquivo baixado da release oficial do autor e gravado em:')}</span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {p().data.dest}
                            </code>
                            <Show when={p().data.replaces}>
                                <span>{t('Já existe um arquivo com esse nome: ele é substituído.')}</span>
                            </Show>
                            <Show when={p().data.removes}>
                                {(old) => <span>{t('A versão anterior sai: {file}', { file: old() })}</span>}
                            </Show>
                        </div>
                        <Show when={p().data.unverified}>
                            <p>
                                {t(
                                    'Não verificado: o site deste mod não publica o SHA-256, então só o tamanho informado pelo servidor é conferido.'
                                )}
                            </p>
                        </Show>
                        <Show when={p().data.note}>{(note) => <p>{t(note())}</p>}</Show>
                    </Modal>
                )}
            </Show>
        </section>
    );
}

const when = (t: number | null) => (t ? day(new Date(t * 1000).toISOString()) : '—');

function ModCard(props: {
    mod: Mod;
    view: ModsView;
    releases: ModRelease[];
    port: string | null;
    /** The target port can load this mod's file. */
    fits: boolean;
    busy: { remove: boolean } | null;
    locked: boolean;
    onAct: (remove: boolean) => void;
}) {
    const m = () => props.mod;
    const entry = () => props.view.installable.find((e) => e.id === m().id);
    const installed = () => (props.port ? props.view.installs[`${props.port}/${m().id}`] : undefined);
    const latest = () => props.releases[0]?.version ?? m().release;
    // The GitHub tag from mods.json first: the install record holds the forge tag, not the Lab's label.
    const current = () => m().release ?? latest();
    const outdated = () => installed() && current() && installed()?.tag !== current();
    const declared = () => props.releases.find((r) => r.ports.length);
    const [showVersions, setShowVersions] = createSignal(false);

    return (
        <article class="flex min-w-0 flex-col gap-3 rounded-card p-4 panel">
            <Show when={m().image}>
                {(src) => (
                    <img
                        src={src()}
                        alt=""
                        loading="lazy"
                        referrerpolicy="no-referrer"
                        class="h-28 w-full rounded-field bg-lift object-cover"
                        onError={(e) => e.currentTarget.remove()}
                    />
                )}
            </Show>
            <div class="flex items-center gap-2">
                <h2 class="min-w-0 flex-1 truncate text-base heading">{m().name}</h2>
                <Show when={props.view.pick === m().id}>
                    <Tag>{t('Destaque')}</Tag>
                </Show>
                <Show when={installed()}>{(i) => <Tag tone="ok">{i().tag}</Tag>}</Show>
                <Show when={m().archived}>
                    <Tag tone="plain">{t('Arquivado')}</Tag>
                </Show>
            </div>
            <p class="line-clamp-2 min-h-10 text-sm text-soft">{m().lead || t('Sem descrição.')}</p>
            <div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-soft tabular-nums">
                <span class="flex items-center gap-1.5" title={t('Curtidas no PortWatch')}>
                    <Glyph svg={favourite} class="size-3.5 text-soft" />
                    {m().likes}
                </span>
                <span class="flex items-center gap-1.5" title={t('Estrelas no GitHub')}>
                    <Glyph svg={star} class="size-3.5 text-warn" />
                    {m().stars}
                </span>
                <Show when={latest()}>{(tag) => <span>{tag()}</span>}</Show>
                <Show when={props.releases[0]?.channel !== 'release' && props.releases[0]?.channel}>
                    {(channel) => <span class="">{channel()}</span>}
                </Show>
                <Show when={m().licence}>{(l) => <span>{l()}</span>}</Show>
            </div>
            <Show when={m().works.length}>
                <div class="flex flex-wrap gap-1.5">
                    <For each={m().works.slice(0, 4)}>
                        {(w) => (
                            <span
                                class="rounded-tag px-2 py-0.5 text-caption font-semibold border tabular-nums"
                                classList={{
                                    'text-ok border-ok/40': w.yes / w.n >= 0.5,
                                    'text-soft border-line': w.yes / w.n < 0.5
                                }}
                                title={t('Funciona no {name}: {yes} de {n} votos', {
                                    name: w.name,
                                    yes: w.yes,
                                    n: w.n
                                })}
                            >
                                {w.name} {w.yes}/{w.n}
                            </span>
                        )}
                    </For>
                </div>
            </Show>
            <Show when={declared()}>
                {(r) => (
                    <p class="text-xs text-soft">
                        <Rich
                            text={
                                r().version !== latest()
                                    ? t('O autor diz que funciona em: {ports} (na {version})', { version: r().version })
                                    : t('O autor diz que funciona em: {ports}')
                            }
                            parts={{
                                ports: () => {
                                    const names = () => r().ports.slice(0, 6).map(portName).join(', ');
                                    return (
                                        <span class="text-ink">
                                            {r().ports.length > 6
                                                ? t('{list} e mais {n}', { list: names(), n: r().ports.length - 6 })
                                                : names()}
                                        </span>
                                    );
                                }
                            }}
                        />
                    </p>
                )}
            </Show>
            <Show when={showVersions()}>
                <ul class="flex flex-col gap-1 text-xs">
                    <For each={props.releases}>
                        {(r) => (
                            <li class="flex items-center gap-3 rounded-field bg-lift px-3 py-1.5">
                                <span class="font-semibold text-strong">{r.version}</span>
                                <Show when={r.channel !== 'release'}>
                                    <span class="text-soft ">{r.channel}</span>
                                </Show>
                                <span class="flex-1 text-soft">{when(r.published)}</span>
                                <Show when={r.url}>
                                    {(url) => (
                                        <button type="button" class="link" onClick={() => open(url())}>
                                            {t('Notas')}
                                        </button>
                                    )}
                                </Show>
                            </li>
                        )}
                    </For>
                </ul>
            </Show>
            <Show when={entry()?.note}>{(note) => <p class="text-xs text-soft">{t(note())}</p>}</Show>
            <div class="mt-auto flex flex-wrap justify-end gap-2">
                <Show when={props.releases.length > 1}>
                    <Button kind="outline" onClick={() => setShowVersions(!showVersions())}>
                        {showVersions() ? t('Esconder versões') : t('Versões ({n})', { n: props.releases.length })}
                    </Button>
                </Show>
                <Show when={m().url}>
                    {(url) => (
                        <Button kind="outline" onClick={() => open(url())}>
                            {url().startsWith('https://github.com/') ? t('Ver no GitHub') : t('Ver na página do autor')}
                        </Button>
                    )}
                </Show>
                <Show when={entry() && props.port && !props.fits && !installed()}>
                    <span class="mr-auto self-center text-xs text-soft">
                        {t('O {name} não carrega este tipo de mod.', { name: portName(props.port ?? '') })}
                    </span>
                </Show>
                <Show when={entry() && props.port}>
                    <Show when={installed()}>
                        <Button kind="danger" disabled={props.locked} onClick={() => props.onAct(true)}>
                            {props.busy?.remove ? t('Removendo…') : t('Remover')}
                        </Button>
                    </Show>
                    <Show when={props.fits && (!installed() || outdated())}>
                        <Button disabled={props.locked} onClick={() => props.onAct(false)}>
                            {props.busy && !props.busy.remove
                                ? t('Instalando…')
                                : outdated()
                                  ? t('Atualizar')
                                  : t('Instalar')}
                        </Button>
                    </Show>
                </Show>
            </div>
        </article>
    );
}
