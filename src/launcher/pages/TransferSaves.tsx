import { createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import type { SaveSource, SaveSources } from '@/launcher/types';
import { day, megabytes } from '@/lib/format';

const latest = (s: SaveSource) => day(new Date(s.newest * 1000).toISOString());

/** "Trazer de outro port": pick where from, then confirm what happens to both folders. */
export function TransferSaves(props: {
    name: string;
    list: SaveSources;
    onClose: () => void;
    onConfirm: (source: SaveSource) => void;
}) {
    const [picked, setPicked] = createSignal<SaveSource | null>(null);
    const from = (s: SaveSource) => s.names.join(', ');

    return (
        <Modal
            title={picked() ? 'Trazer estes saves?' : 'Trazer de outro port'}
            onClose={props.onClose}
            actions={
                <>
                    <Button kind="outline" onClick={() => (picked() ? setPicked(null) : props.onClose())}>
                        {picked() ? 'Escolher outro' : 'Cancelar'}
                    </Button>
                    <Show when={picked()}>
                        {(s) => <Button onClick={() => props.onConfirm(s())}>Copiar saves</Button>}
                    </Show>
                </>
            }
        >
            <Show
                when={picked()}
                fallback={
                    <div class="-mx-2 flex max-h-[45vh] flex-col gap-1.5 overflow-y-auto px-2">
                        <For each={props.list.sources}>
                            {(s) => (
                                <button
                                    type="button"
                                    class="flex min-h-12 shrink-0 cursor-pointer items-center gap-3 rounded-field px-4 py-2 text-left text-sm panel pressable"
                                    onClick={() => setPicked(s)}
                                >
                                    <b class="min-w-0 flex-1 text-strong">{from(s)}</b>
                                    <span class="text-xs text-soft tabular-nums">{latest(s)}</span>
                                    <span class="w-16 text-right text-xs text-soft tabular-nums">
                                        {megabytes(s.size)}
                                    </span>
                                </button>
                            )}
                        </For>
                    </div>
                }
            >
                {(s) => (
                    <>
                        <div class="flex flex-col gap-1">
                            <span>De {from(s())} (só leitura, nada muda lá):</span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {s().dir}
                            </code>
                        </div>
                        <div class="flex flex-col gap-1">
                            <span>Para {props.name}:</span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {props.list.dir}
                            </code>
                        </div>
                        <p>
                            {props.list.hasSaves
                                ? 'Os saves que este port tem agora são trocados por estes. Antes, fazemos um backup deles: para desfazer, use Restaurar.'
                                : 'Este port ainda não tem saves.'}{' '}
                            Os arquivos de configuração soltos na pasta de saves deste port ficam como estão.
                        </p>
                        <Show when={!s().sameFormat}>
                            <p class="text-bad">
                                Não dá para garantir que os dois gravam do mesmo jeito: este port pode não reconhecer o
                                save.
                            </p>
                        </Show>
                    </>
                )}
            </Show>
        </Modal>
    );
}
