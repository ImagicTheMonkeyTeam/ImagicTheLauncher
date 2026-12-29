import { createResource, createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import search from '@/icons/search-01.svg?raw';
import shield from '@/icons/shield.svg?raw';
import { SaveProgress } from '@/launcher/pages/SaveProgress';
import { TransferSaves } from '@/launcher/pages/TransferSaves';
import { busy as anyBusy, playing, pushBanner } from '@/launcher/store';
import type { SaveBackup, SaveSource, SaveSources, SavesView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { megabytes } from '@/lib/format';
import { locale, t } from '@/lib/i18n';

const REASON: Record<string, string> = {
    jogar: /* t */ 'Antes de jogar',
    atualizar: /* t */ 'Antes de atualizar',
    manual: /* t */ 'Feito por você',
    restaurar: /* t */ 'Antes de restaurar',
    desinstalar: /* t */ 'Antes de desinstalar',
    importado: /* t */ 'Importado',
    trazer: /* t */ 'Antes de trazer de outro port'
};

const when = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString(locale(), {
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit'
    });

/** Above this many backups the list gets a search field. */
const SEARCH_FROM = 9;

/** Save backups of one port: automatic before playing and updating, plus restore, import and export. */
export function Saves(props: { id: string; name: string }) {
    const [view, { refetch }] = createResource(
        () => props.id,
        (id) => call<SavesView>('saves_view', { id })
    );
    const [others, { refetch: relist }] = createResource(
        () => props.id,
        (id) => call<SaveSources>('saves_sources', { id })
    );
    const [transferring, setTransferring] = createSignal(false);
    const [busy, setBusy] = createSignal(false);
    const transfer = (source: SaveSource) => {
        setTransferring(false);
        act(
            () => call('saves_transfer', { id: props.id, from: source.id }),
            (kept) =>
                kept
                    ? t('Saves copiados para o {name}. Para desfazer: Restaurar "Antes de trazer de outro port".', {
                          name: props.name
                      })
                    : t('Saves copiados para o {name}.', { name: props.name }),
            true
        );
    };
    const [restoring, setRestoring] = createSignal<SaveBackup | null>(null);
    const [naming, setNaming] = createSignal<SaveBackup | null>(null);
    const [label, setLabel] = createSignal('');
    const [query, setQuery] = createSignal('');
    const shown = (all: SaveBackup[]) => {
        const q = all.length < SEARCH_FROM ? '' : query().trim().toLocaleLowerCase(locale());
        if (!q) return all;
        return all.filter((b) =>
            `${b.label ?? ''} ${t(REASON[b.reason] ?? b.reason)} ${when(b.created)}`
                .toLocaleLowerCase(locale())
                .includes(q)
        );
    };
    const saveLabel = (b: SaveBackup) => {
        const text = label().trim();
        setNaming(null);
        act(
            () => call('saves_label', { id: props.id, name: b.name, label: text }),
            text ? t('Backup chamado "{name}". Ele não sai sozinho.', { name: text }) : t('Nome tirado do backup.'),
            true
        );
    };
    // `null` from backup and import means nothing was done (unchanged saves, dialog closed); a
    // restore answers nothing at all and always says it worked.
    const act = async (run: () => Promise<unknown>, ok: string | ((result: unknown) => string), always = false) => {
        setBusy(true);
        try {
            const result = await run();
            if (result !== null || always)
                pushBanner({
                    id: `saves:${props.id}`,
                    tone: 'success',
                    text: typeof ok === 'string' ? ok : ok(result)
                });
        } catch (error) {
            pushBanner({ id: `saves:${props.id}`, tone: 'danger', text: reason(error) });
        } finally {
            setBusy(false);
            refetch();
            relist();
        }
    };

    return (
        <Show
            when={settled(view)}
            fallback={
                <Show when={view.state === 'errored'}>
                    <SectionTitle icon={shield}>{t('Saves')}</SectionTitle>
                    <Note>{t('Não foi possível ler os saves deste port. {error}', { error: reason(view.error) })}</Note>
                </Show>
            }
        >
            {(v) => (
                <>
                    <SectionTitle
                        icon={shield}
                        actions={
                            <Show when={v().known}>
                                <div class="flex flex-wrap justify-end gap-2">
                                    <Show when={settled(others)?.sources.length}>
                                        <Button
                                            kind="outline"
                                            disabled={busy() || playing() !== null || anyBusy()}
                                            onClick={() => setTransferring(true)}
                                        >
                                            {t('Trazer de outro port')}
                                        </Button>
                                    </Show>
                                    <Button
                                        kind="outline"
                                        disabled={busy()}
                                        onClick={() =>
                                            act(() => call('saves_import', { id: props.id }), t('Backup importado.'))
                                        }
                                    >
                                        {t('Importar')}
                                    </Button>
                                    <Button
                                        kind="outline"
                                        disabled={busy() || !v().exists}
                                        onClick={() =>
                                            act(
                                                () => call('saves_backup', { id: props.id }),
                                                t('Backup dos saves feito.')
                                            )
                                        }
                                    >
                                        {t('Fazer backup agora')}
                                    </Button>
                                </div>
                            </Show>
                        }
                    >
                        {t('Saves')}
                    </SectionTitle>
                    <Show
                        when={v().known}
                        fallback={
                            <Note>
                                {t(
                                    'O autor não documenta onde este port guarda os saves, então o backup automático fica desligado para ele.'
                                )}
                            </Note>
                        }
                    >
                        <Note>
                            {t(
                                'Backup automático antes de jogar e antes de atualizar, só quando algo mudou. Guardamos os {n} automáticos mais recentes; os feitos por você, os importados e os com nome não saem sozinhos.',
                                { n: v().keep }
                            )}
                        </Note>
                        <p class="shrink-0 truncate text-xs text-soft" title={v().dir ?? ''}>
                            {t('Pasta: {path}', { path: v().dir ?? '—' })}
                            {v().exists ? '' : ` ${t('(ainda não existe: jogue uma vez)')}`}
                        </p>
                        <SaveProgress id={props.id} />
                        <Show when={settled(others)?.hasSaves === false && settled(others)?.sources[0]}>
                            {(first) => (
                                <p class="shrink-0 text-sm text-ink">
                                    {t('Este port ainda não tem saves. O {name} tem: use "Trazer de outro port".', {
                                        name: first().names[0]
                                    })}
                                </p>
                            )}
                        </Show>
                        <Show when={v().shared.length}>
                            <Note>
                                {t('Esta pasta é a mesma de: {ports}. Restaurar troca os saves deles também.', {
                                    ports: v().shared.join(', ')
                                })}
                            </Note>
                        </Show>
                        <Show
                            when={v().backups.length}
                            fallback={<p class="text-sm text-soft">{t('Nenhum backup ainda.')}</p>}
                        >
                            <Show when={v().backups.length >= SEARCH_FROM}>
                                <label class="flex h-10 shrink-0 items-center gap-2 rounded-field px-3 panel focus-within:border-flame">
                                    <Glyph svg={search} class="size-4 text-soft" />
                                    <input
                                        type="search"
                                        aria-label={t('Buscar backup')}
                                        placeholder={t('Buscar por nome, motivo ou data')}
                                        class="min-w-0 flex-1 bg-transparent text-sm text-ink outline-none placeholder:text-soft"
                                        value={query()}
                                        onInput={(e) => setQuery(e.currentTarget.value)}
                                    />
                                </label>
                                <Show when={!shown(v().backups).length}>
                                    <p class="text-sm text-soft">{t('Nenhum backup com esse texto.')}</p>
                                </Show>
                            </Show>
                            <div class="flex flex-col gap-1.5">
                                <For each={shown(v().backups)}>
                                    {(b) => (
                                        <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-1.5 text-sm panel">
                                            <span class="flex min-w-0 flex-1 flex-col">
                                                <b class="truncate text-strong tabular-nums" title={b.label ?? ''}>
                                                    {b.label ?? when(b.created)}
                                                </b>
                                                <span class="truncate text-xs text-soft">
                                                    <Show when={b.label}>{when(b.created)} · </Show>
                                                    {t(REASON[b.reason] ?? b.reason)}
                                                </span>
                                            </span>
                                            <span class="text-xs text-soft tabular-nums">{megabytes(b.size)}</span>
                                            <Button
                                                kind="outline"
                                                class="w-28"
                                                disabled={busy() || playing() !== null || anyBusy()}
                                                onClick={() => {
                                                    setLabel(b.label ?? '');
                                                    setNaming(b);
                                                }}
                                            >
                                                {b.label ? t('Renomear') : t('Dar nome')}
                                            </Button>
                                            <Button
                                                kind="outline"
                                                disabled={busy()}
                                                onClick={() =>
                                                    act(
                                                        () => call('saves_export', { id: props.id, name: b.name }),
                                                        t('Backup exportado.')
                                                    )
                                                }
                                            >
                                                {t('Exportar')}
                                            </Button>
                                            <Button
                                                kind="outline"
                                                disabled={busy() || playing() !== null || anyBusy()}
                                                onClick={() => setRestoring(b)}
                                            >
                                                {t('Restaurar')}
                                            </Button>
                                        </div>
                                    )}
                                </For>
                            </div>
                        </Show>
                    </Show>
                    <Show when={transferring() && settled(others)}>
                        {(list) => (
                            <TransferSaves
                                name={props.name}
                                list={list()}
                                onClose={() => setTransferring(false)}
                                onConfirm={transfer}
                            />
                        )}
                    </Show>
                    <Show when={naming()} keyed>
                        {(b) => (
                            <Modal
                                title={t('Nome do backup')}
                                onClose={() => setNaming(null)}
                                actions={
                                    <>
                                        <Button kind="outline" onClick={() => setNaming(null)}>
                                            {t('Cancelar')}
                                        </Button>
                                        <Button onClick={() => saveLabel(b)}>{t('Salvar')}</Button>
                                    </>
                                }
                            >
                                <label class="flex flex-col gap-1.5">
                                    {t('Nome do backup de {date}', { date: when(b.created) })}
                                    <input
                                        type="text"
                                        maxLength={60}
                                        placeholder={t('Antes da missão do banco')}
                                        class="h-10 rounded-field px-3 text-ink outline-none panel placeholder:text-soft focus:border-flame"
                                        value={label()}
                                        onInput={(e) => setLabel(e.currentTarget.value)}
                                        onKeyDown={(e) => e.key === 'Enter' && saveLabel(b)}
                                    />
                                </label>
                                <p>
                                    {t(
                                        'Com nome, o backup não sai no rodízio automático. Sem nome, ele volta ao rodízio.'
                                    )}
                                </p>
                            </Modal>
                        )}
                    </Show>
                    <Show when={restoring()}>
                        {(b) => (
                            <Modal
                                title={t('Restaurar saves?')}
                                onClose={() => setRestoring(null)}
                                actions={
                                    <>
                                        <Button kind="outline" onClick={() => setRestoring(null)}>
                                            {t('Cancelar')}
                                        </Button>
                                        <Button
                                            onClick={() => {
                                                // Read before closing: closing ends the <Show> that holds b().
                                                const name = b().name;
                                                setRestoring(null);
                                                act(
                                                    () => call('saves_restore', { id: props.id, name }),
                                                    (kept) =>
                                                        kept
                                                            ? t(
                                                                  'Saves do {name} restaurados. A pasta anterior virou o backup "Antes de restaurar".',
                                                                  {
                                                                      name: props.name
                                                                  }
                                                              )
                                                            : t('Saves do {name} restaurados.', { name: props.name }),
                                                    true
                                                );
                                            }}
                                        >
                                            {t('Restaurar')}
                                        </Button>
                                    </>
                                }
                            >
                                <p>
                                    {t(
                                        'Os saves voltam para {date} ({name}). Antes, fazemos um backup dos saves de agora, assim dá para desfazer.',
                                        {
                                            date: when(b().created),
                                            name: b().label ?? t(REASON[b().reason] ?? b().reason)
                                        }
                                    )}
                                </p>
                            </Modal>
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
