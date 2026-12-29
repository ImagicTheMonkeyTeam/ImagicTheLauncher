import { createResource, createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import { busy, playing, pushBanner, refreshBoot } from '@/launcher/store';
import type { DiskUsage } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { size } from '@/lib/format';

type Clear = 'downloads_clear' | 'previous_clear';

const ASK: Record<Clear, { title: string; text: string }> = {
    downloads_clear: {
        title: 'Apagar downloads guardados?',
        text: 'Saem os pacotes baixados e os downloads pela metade. Quem estava pela metade começa do zero.'
    },
    previous_clear: {
        title: 'Apagar versões anteriores?',
        text: 'Saem as versões guardadas de todos os ports. "Voltar para a anterior" deixa de funcionar sem baixar de novo. Saves, mods e backups não são apagados.'
    }
};

const ROW = 'grid min-h-12 shrink-0 grid-cols-[1fr_7rem_7rem] items-center gap-3 rounded-field px-4 text-sm panel';

/** "Espaço em disco": measured only when asked. */
export function DiskSpace() {
    const [asked, setAsked] = createSignal(false);
    const [usage, { refetch }] = createResource(asked, () => call<DiskUsage>('disk_usage'));
    const [asking, setAsking] = createSignal<Clear | null>(null);
    const [clearing, setClearing] = createSignal(false);
    const locked = () => clearing() || busy() || !!playing() || usage.loading;
    const previous = () => (settled(usage)?.ports ?? []).reduce((t, p) => t + p.previous, 0);
    const total = () => {
        const u = settled(usage);
        return u ? u.ports.reduce((t, p) => t + p.current + p.previous, u.backups + u.downloads) : 0;
    };
    const clear = async (command: Clear) => {
        setClearing(true);
        try {
            pushBanner({ id: 'space', tone: 'success', text: await call<string>(command) });
        } catch (error) {
            pushBanner({ id: 'space', tone: 'danger', text: reason(error) });
        } finally {
            setClearing(false);
            refetch();
            refreshBoot().catch(() => null);
        }
    };

    return (
        <>
            <SectionTitle
                actions={
                    <Button
                        kind="outline"
                        disabled={usage.loading}
                        onClick={() => (asked() ? refetch() : setAsked(true))}
                    >
                        {usage.loading ? 'Calculando…' : asked() ? 'Calcular de novo' : 'Calcular'}
                    </Button>
                }
            >
                Espaço em disco
            </SectionTitle>
            <Show when={usage.state === 'errored'}>
                <Note>Não foi possível calcular. {reason(usage.error)}</Note>
            </Show>
            <Show when={settled(usage)}>
                {(u) => (
                    <div class="flex flex-col gap-1.5">
                        <div class="grid shrink-0 grid-cols-[1fr_7rem_7rem] gap-3 px-4 text-caption font-medium text-soft">
                            <span />
                            <span class="text-right">Tamanho</span>
                            <span class="text-right">Anterior</span>
                        </div>
                        <For each={u().ports}>
                            {(p) => (
                                <div class={ROW}>
                                    <span class="truncate">{p.name}</span>
                                    <span class="text-right tabular-nums">{size(p.current)}</span>
                                    <span class="text-right text-soft tabular-nums">
                                        {p.previous ? size(p.previous) : '—'}
                                    </span>
                                </div>
                            )}
                        </For>
                        <div class={ROW}>
                            <span>Backups de saves</span>
                            <span class="text-right tabular-nums">{size(u().backups)}</span>
                        </div>
                        <div class={ROW}>
                            <span>Downloads guardados</span>
                            <span class="text-right tabular-nums">{size(u().downloads)}</span>
                        </div>
                        <div class={ROW}>
                            <b class="text-strong">Total</b>
                            <b class="text-right text-strong tabular-nums">{size(total())}</b>
                        </div>
                        <div class="flex flex-wrap items-center justify-between gap-3 px-4 py-1">
                            <span class="text-xs text-soft">
                                {u()
                                    .disks.map((d) => `${size(d.free)} livres em ${d.name}`)
                                    .join(' · ')}
                            </span>
                            <div class="flex gap-2">
                                <Button
                                    kind="outline"
                                    disabled={locked() || !u().downloads}
                                    onClick={() => setAsking('downloads_clear')}
                                >
                                    Limpar downloads
                                </Button>
                                <Button
                                    kind="outline"
                                    disabled={locked() || !previous()}
                                    onClick={() => setAsking('previous_clear')}
                                >
                                    Limpar versões anteriores
                                </Button>
                            </div>
                        </div>
                    </div>
                )}
            </Show>
            <Show when={asking()} keyed>
                {(command) => (
                    <Modal
                        title={ASK[command].title}
                        onClose={() => setAsking(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => setAsking(null)}>
                                    Cancelar
                                </Button>
                                <Button
                                    kind="danger"
                                    onClick={() => {
                                        setAsking(null);
                                        clear(command);
                                    }}
                                >
                                    Limpar
                                </Button>
                            </>
                        }
                    >
                        <p>{ASK[command].text}</p>
                    </Modal>
                )}
            </Show>
        </>
    );
}
