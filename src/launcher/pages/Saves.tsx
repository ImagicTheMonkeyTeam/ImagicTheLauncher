import { createResource, createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import shield from '@/icons/shield.svg?raw';
import { TransferSaves } from '@/launcher/pages/TransferSaves';
import { busy as anyBusy, playing, pushBanner } from '@/launcher/store';
import type { SaveBackup, SaveSource, SaveSources, SavesView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { megabytes } from '@/lib/format';

const REASON: Record<string, string> = {
    jogar: 'Antes de jogar',
    atualizar: 'Antes de atualizar',
    manual: 'Feito por você',
    restaurar: 'Antes de restaurar',
    desinstalar: 'Antes de desinstalar',
    importado: 'Importado',
    trazer: 'Antes de trazer de outro port'
};

const when = (seconds: number) =>
    new Date(seconds * 1000).toLocaleString('pt-BR', {
        day: '2-digit',
        month: '2-digit',
        year: 'numeric',
        hour: '2-digit',
        minute: '2-digit'
    });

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
                    ? `Saves copiados para o ${props.name}. Para desfazer: Restaurar "Antes de trazer de outro port".`
                    : `Saves copiados para o ${props.name}.`,
            true
        );
    };
    const [restoring, setRestoring] = createSignal<SaveBackup | null>(null);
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
                    <SectionTitle icon={shield}>Saves</SectionTitle>
                    <Note>Não foi possível ler os saves deste port. {reason(view.error)}</Note>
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
                                            Trazer de outro port
                                        </Button>
                                    </Show>
                                    <Button
                                        kind="outline"
                                        disabled={busy()}
                                        onClick={() =>
                                            act(() => call('saves_import', { id: props.id }), 'Backup importado.')
                                        }
                                    >
                                        Importar
                                    </Button>
                                    <Button
                                        kind="outline"
                                        disabled={busy() || !v().exists}
                                        onClick={() =>
                                            act(() => call('saves_backup', { id: props.id }), 'Backup dos saves feito.')
                                        }
                                    >
                                        Fazer backup agora
                                    </Button>
                                </div>
                            </Show>
                        }
                    >
                        Saves
                    </SectionTitle>
                    <Show
                        when={v().known}
                        fallback={
                            <Note>
                                O autor não documenta onde este port guarda os saves, então o backup automático fica
                                desligado para ele.
                            </Note>
                        }
                    >
                        <Note>
                            Backup automático antes de jogar e antes de atualizar, só quando algo mudou. Guardamos os{' '}
                            {v().keep} automáticos mais recentes; os feitos por você e os importados não saem sozinhos.
                        </Note>
                        <p class="shrink-0 truncate text-xs text-soft" title={v().dir ?? ''}>
                            Pasta: {v().dir ?? '—'}
                            {v().exists ? '' : ' (ainda não existe: jogue uma vez)'}
                        </p>
                        <Show when={settled(others)?.hasSaves === false && settled(others)?.sources[0]}>
                            {(first) => (
                                <p class="shrink-0 text-sm text-ink">
                                    Este port ainda não tem saves. O {first().names[0]} tem: use "Trazer de outro port".
                                </p>
                            )}
                        </Show>
                        <Show when={v().shared.length}>
                            <Note>
                                Esta pasta é a mesma de: {v().shared.join(', ')}. Restaurar troca os saves deles também.
                            </Note>
                        </Show>
                        <Show
                            when={v().backups.length}
                            fallback={<p class="text-sm text-soft">Nenhum backup ainda.</p>}
                        >
                            <div class="flex flex-col gap-1.5">
                                <For each={v().backups}>
                                    {(b) => (
                                        <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-1.5 text-sm panel">
                                            <span class="flex min-w-0 flex-1 flex-col">
                                                <b class="text-strong tabular-nums">{when(b.created)}</b>
                                                <span class="truncate text-xs text-soft">
                                                    {REASON[b.reason] ?? b.reason}
                                                </span>
                                            </span>
                                            <span class="text-xs text-soft tabular-nums">{megabytes(b.size)}</span>
                                            <Button
                                                kind="outline"
                                                disabled={busy()}
                                                onClick={() =>
                                                    act(
                                                        () => call('saves_export', { id: props.id, name: b.name }),
                                                        'Backup exportado.'
                                                    )
                                                }
                                            >
                                                Exportar
                                            </Button>
                                            <Button
                                                kind="outline"
                                                disabled={busy() || playing() !== null || anyBusy()}
                                                onClick={() => setRestoring(b)}
                                            >
                                                Restaurar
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
                    <Show when={restoring()}>
                        {(b) => (
                            <Modal
                                title="Restaurar saves?"
                                onClose={() => setRestoring(null)}
                                actions={
                                    <>
                                        <Button kind="outline" onClick={() => setRestoring(null)}>
                                            Cancelar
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
                                                            ? `Saves do ${props.name} restaurados. A pasta anterior virou o backup "Antes de restaurar".`
                                                            : `Saves do ${props.name} restaurados.`,
                                                    true
                                                );
                                            }}
                                        >
                                            Restaurar
                                        </Button>
                                    </>
                                }
                            >
                                <p>
                                    Os saves voltam para {when(b().created)} ({REASON[b().reason] ?? b().reason}).
                                    Antes, fazemos um backup dos saves de agora, assim dá para desfazer.
                                </p>
                            </Modal>
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
