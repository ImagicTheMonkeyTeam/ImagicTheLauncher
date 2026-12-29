import { createSignal, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { adoptPort, pushBanner } from '@/launcher/store';
import type { FoundPort } from '@/launcher/types';
import { call, reason } from '@/lib/api';
import { megabytes } from '@/lib/format';

/** "Já tenho este port": pick the folder, see what was found, then record it. */
export function Adopt(props: { id: string; name: string; disabled: boolean }) {
    const [found, setFound] = createSignal<FoundPort | null>(null);
    const [looking, setLooking] = createSignal(false);
    const pick = async () => {
        setLooking(true);
        try {
            setFound(await call<FoundPort | null>('adopt_pick', { id: props.id }));
        } catch (error) {
            pushBanner({ id: `port-result:${props.id}`, tone: 'danger', text: reason(error) });
        } finally {
            setLooking(false);
        }
    };

    return (
        <>
            <Button kind="outline" disabled={props.disabled || looking()} onClick={pick}>
                {looking() ? 'Conferindo…' : 'Já tenho este port'}
            </Button>
            <Show when={found()}>
                {(f) => (
                    <Modal
                        title={`Usar este ${props.name}?`}
                        onClose={() => setFound(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => setFound(null)}>
                                    Cancelar
                                </Button>
                                <Button
                                    onClick={() => {
                                        // Read before closing: closing ends the <Show> that holds f().
                                        const path = f().path;
                                        setFound(null);
                                        adoptPort(props.id, path);
                                    }}
                                >
                                    {f().inPlace ? 'Usar esta pasta' : 'Copiar e usar'}
                                </Button>
                            </>
                        }
                    >
                        <div class="flex flex-col gap-1">
                            <span>
                                Achamos o {f().exe} ({megabytes(f().size)}, {f().files} arquivos) em:
                            </span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {f().path}
                            </code>
                        </div>
                        <Show
                            when={!f().inPlace}
                            fallback={<p>Ela já está no lugar certo: nada é copiado, movido ou apagado.</p>}
                        >
                            <div class="flex flex-col gap-1">
                                <span>A pasta é copiada para a pasta do jogo. A original fica como está:</span>
                                <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                    {f().dest}
                                </code>
                            </div>
                        </Show>
                        <p>
                            A versão aparece como desconhecida; você pode instalar a oficial depois, e esta fica
                            guardada até a atualização seguinte. Atualizar e Desinstalar passam a valer para a pasta do
                            launcher.
                        </p>
                    </Modal>
                )}
            </Show>
        </>
    );
}
