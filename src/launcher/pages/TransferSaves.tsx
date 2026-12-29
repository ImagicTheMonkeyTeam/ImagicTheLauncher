import { createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { SaveProgress } from '@/launcher/pages/SaveProgress';
import type { SaveSource, SaveSources } from '@/launcher/types';
import { day, megabytes } from '@/lib/format';
import { t } from '@/lib/i18n';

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
            title={picked() ? t('Trazer estes saves?') : t('Trazer de outro port')}
            onClose={props.onClose}
            actions={
                <>
                    <Button kind="outline" onClick={() => (picked() ? setPicked(null) : props.onClose())}>
                        {picked() ? t('Escolher outro') : t('Cancelar')}
                    </Button>
                    <Show when={picked()}>
                        {(s) => <Button onClick={() => props.onConfirm(s())}>{t('Copiar saves')}</Button>}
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
                            <span>{t('De {name} (só leitura, nada muda lá):', { name: from(s()) })}</span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {s().dir}
                            </code>
                            <SaveProgress id={s().id} class="text-xs" />
                        </div>
                        <div class="flex flex-col gap-1">
                            <span>{t('Para {name}:', { name: props.name })}</span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {props.list.dir}
                            </code>
                        </div>
                        <p>
                            {props.list.hasSaves
                                ? t(
                                      'Os saves que este port tem agora são trocados por estes. Antes, fazemos um backup deles: para desfazer, use Restaurar.'
                                  )
                                : t('Este port ainda não tem saves.')}{' '}
                            {t('Os arquivos de configuração soltos na pasta de saves deste port ficam como estão.')}
                        </p>
                        <Show when={!s().sameFormat}>
                            <p class="text-bad">
                                {t(
                                    'Não dá para garantir que os dois gravam do mesmo jeito: este port pode não reconhecer o save.'
                                )}
                            </p>
                        </Show>
                    </>
                )}
            </Show>
        </Modal>
    );
}
