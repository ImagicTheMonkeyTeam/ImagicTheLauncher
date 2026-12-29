import { createSignal, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { SectionTitle } from '@/components/SectionTitle';
import { pushBanner } from '@/launcher/store';
import { call, reason } from '@/lib/api';
import { t } from '@/lib/i18n';

/** Last thing on the page's settings: away from "Jogar", and with every consequence said first. */
export function Uninstall(props: { id: string; name: string; disabled: boolean; onConfirm: () => void }) {
    const [removing, setRemoving] = createSignal<{ dir: string; savesInside: boolean; savesKnown: boolean } | null>(
        null
    );
    // The backend runs every check first: a refusal shows before the dialog opens.
    const askUninstall = () =>
        call<{ dir: string; savesInside: boolean; savesKnown: boolean }>('port_uninstall', { id: props.id, dry: true })
            .then(setRemoving)
            .catch((error) => pushBanner({ id: `port-result:${props.id}`, tone: 'danger', text: reason(error) }));

    return (
        <>
            <SectionTitle
                actions={
                    <Button kind="danger" disabled={props.disabled} onClick={askUninstall}>
                        {t('Desinstalar')}
                    </Button>
                }
            >
                {t('Tirar este port do PC')}
            </SectionTitle>
            <Show when={removing()}>
                {(plan) => (
                    <Modal
                        title={t('Desinstalar {name}?', { name: props.name })}
                        onClose={() => setRemoving(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => setRemoving(null)}>
                                    {t('Cancelar')}
                                </Button>
                                <Button
                                    kind="danger"
                                    onClick={() => {
                                        setRemoving(null);
                                        props.onConfirm();
                                    }}
                                >
                                    {t('Desinstalar')}
                                </Button>
                            </>
                        }
                    >
                        <div class="flex flex-col gap-1">
                            <span>
                                {t(
                                    'Sai do PC a pasta do port, com a versão guardada para voltar e os mods instalados nele:'
                                )}
                            </span>
                            <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                {plan().dir}
                            </code>
                        </div>
                        <p>
                            {plan().savesInside
                                ? t('Há saves dentro dessa pasta: antes de apagar, o launcher faz um backup deles.')
                                : plan().savesKnown
                                  ? t('Os saves ficam fora da pasta do port e continuam no PC.')
                                  : t(
                                        'Não sabemos onde este port guarda os saves e não achamos nenhum nessa pasta. Se você tem progresso nele, copie antes.'
                                    )}{' '}
                            {plan().savesKnown
                                ? t(
                                      'Os backups de saves continuam guardados e voltam a aparecer em Saves se você instalar de novo.'
                                  )
                                : t('Os backups ficam na pasta de dados do launcher. Veja onde em Configurações.')}
                        </p>
                    </Modal>
                )}
            </Show>
        </>
    );
}
