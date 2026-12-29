import { createEffect, createResource, createSignal, on, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Meter } from '@/components/Meter';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import { Tag } from '@/components/Tag';
import pkg from '@/icons/package.svg?raw';
import { busy, playing, progress, putSixm, sixmWork, takeSixm } from '@/launcher/store';
import type { Port, SixmPortView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { megabytes } from '@/lib/format';
import { t } from '@/lib/i18n';

const STATUS = {
    noEngine: { tone: 'plain', text: /* t */ 'Não dá para instalar' },
    noLoader: { tone: 'bad', text: /* t */ 'Este port não carrega mods' },
    absent: { tone: 'plain', text: /* t */ 'Não instalado' },
    incomplete: { tone: 'bad', text: /* t */ 'Instalação incompleta' },
    installed: { tone: 'ok', text: /* t */ 'Instalado' }
} as const;

/** Whether this port was tested with 6M, as our list says. */
const tested = (port: Port) =>
    port.sixm === 'works'
        ? t('O 6M abre neste port.')
        : port.sixm === 'fails'
          ? t('O 6M não abre neste port.')
          : t('Ainda não testamos o 6M neste port.');

/** "6M neste port": what is there, install or update, and take out what the launcher put in. */
export function SixmPort(props: { port: Port; tag: string }) {
    const [view, { refetch }] = createResource(
        () => props.port.id,
        (id) => call<SixmPortView>('sixm_port_view', { id })
    );
    createEffect(on([playing, () => props.tag, sixmWork], () => !sixmWork() && refetch(), { defer: true }));
    const [asking, setAsking] = createSignal(false);
    const working = () => (sixmWork()?.id === props.port.id ? sixmWork() : null);
    const locked = () => !!sixmWork() || busy() || !!playing();
    const download = () => progress().fastermp;

    return (
        <>
            <SectionTitle
                icon={pkg}
                actions={
                    <Show when={settled(view)}>
                        {(v) => (
                            <div class="flex gap-2">
                                <Show when={v().removable}>
                                    <Button kind="danger" disabled={locked()} onClick={() => setAsking(true)}>
                                        {t('Tirar o 6M deste port')}
                                    </Button>
                                </Show>
                                <Show when={v().status !== 'noEngine' && v().status !== 'noLoader'}>
                                    <Button kind="outline" disabled={locked()} onClick={() => putSixm(props.port.id)}>
                                        {working()
                                            ? t('Aguarde…')
                                            : v().status === 'installed'
                                              ? t('Atualizar')
                                              : t('Instalar 6M neste port')}
                                    </Button>
                                </Show>
                            </div>
                        )}
                    </Show>
                }
            >
                {t('6M neste port')}
            </SectionTitle>
            <Show
                when={settled(view)}
                fallback={
                    <Note>
                        {view.state === 'errored'
                            ? t('Não foi possível ver o 6M deste port. {error}', { error: reason(view.error) })
                            : t('Conferindo o 6M neste port…')}
                    </Note>
                }
            >
                {(v) => (
                    <div class="flex flex-col gap-2 rounded-card p-4 text-sm panel">
                        <div class="flex min-h-6 items-center gap-3">
                            <Tag tone={STATUS[v().status].tone}>{t(STATUS[v().status].text)}</Tag>
                            <Show when={v().build}>{(b) => <span class="text-soft">build {b()}</span>}</Show>
                        </div>
                        <Show when={v().status !== 'noLoader' && v().status !== 'noEngine'}>
                            <p class="text-soft">
                                {tested(props.port)} {t(props.port.sixmNote ?? '')}
                            </p>
                        </Show>
                        <Show when={v().status === 'noEngine'}>
                            <p class="text-soft">
                                {t(
                                    'Este port abre pelo programa do autor e não sabemos com segurança qual é o motor dele. Para não gravar no lugar errado, o launcher não instala o 6M aqui.'
                                )}
                            </p>
                        </Show>
                        <Show when={v().shared}>
                            {(dir) => (
                                <p class="break-all text-warn">
                                    {t(
                                        'A pasta de mods deste motor fica fora do port: {dir}. O 6M ali vale para todos os ports que usam essa pasta.',
                                        { dir: dir() }
                                    )}
                                </p>
                            )}
                        </Show>
                        <Show when={v().onlyFrom6m}>
                            <p class="text-warn">
                                {t(
                                    'Neste port o 6M só carrega quando o jogo é aberto pelo programa do 6M, na página Servidores.'
                                )}
                            </p>
                        </Show>
                        <Show when={v().problem}>{(why) => <p class="text-bad">{why()}</p>}</Show>
                        <Show when={working()}>
                            {(w) => (
                                <div class="flex flex-col gap-2">
                                    <span class="text-strong">
                                        {w().removing
                                            ? t('Tirando o 6M…')
                                            : download()
                                              ? t('Baixando o 6M do site oficial… {size}', {
                                                    size: megabytes(download()?.done ?? 0)
                                                })
                                              : t('O instalador do 6M está trabalhando. Pode levar alguns minutos.')}
                                    </span>
                                    <Meter value={1} class="animate-pulse" />
                                </div>
                            )}
                        </Show>
                    </div>
                )}
            </Show>
            <Show when={asking()}>
                <Modal
                    title={t('Tirar o 6M deste port?')}
                    onClose={() => setAsking(false)}
                    actions={
                        <>
                            <Button kind="outline" onClick={() => setAsking(false)}>
                                {t('Cancelar')}
                            </Button>
                            <Button
                                kind="danger"
                                disabled={locked()}
                                onClick={() => {
                                    setAsking(false);
                                    takeSixm(props.port.id);
                                }}
                            >
                                {t('Tirar o 6M')}
                            </Button>
                        </>
                    }
                >
                    <p>
                        {t(
                            'Saem só as DLLs do 6M que o launcher colocou. O port, os saves e os outros mods ficam como estão.'
                        )}
                    </p>
                </Modal>
            </Show>
        </>
    );
}
