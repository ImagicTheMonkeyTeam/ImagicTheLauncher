import { createEffect, createResource, createSignal, on, onCleanup, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Meter } from '@/components/Meter';
import { Modal } from '@/components/Modal';
import { SectionTitle } from '@/components/SectionTitle';
import hourglass from '@/icons/hourglass.svg?raw';
import { busy, playing, prepared, prepareShaders, preparing, pushBanner, stopShaders } from '@/launcher/store';
import type { ShaderProgress, ShaderView } from '@/launcher/types';
import { call, settled } from '@/lib/api';
import { day, decimal, duration, size } from '@/lib/format';
import { t } from '@/lib/i18n';

const elapsed = (seconds: number) => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;

const count = (p: ShaderProgress) => {
    const done = decimal(p.done, 0);
    const total = decimal(p.total, 0);
    if (p.step === 'shaders') return t('Lendo os shaders: {done} de {total}.', { done, total });
    if (p.step === 'pipelines') return t('Montando os pipelines: {done} de {total}.', { done, total });
    return t('{done} de {total} prontos.', { done, total });
};

/** "Preparar agora" and the shader cache of an installed port; nothing for ports that document neither. */
export function Shaders(props: { id: string; name: string; tag: string }) {
    const [view, { refetch }] = createResource(
        () => props.id,
        (id) => call<ShaderView>('shaders_view', { id })
    );
    const running = () => (preparing()?.id === props.id ? preparing() : null);
    createEffect(
        on([() => !!running(), () => props.tag, () => playing() === props.id], () => refetch(), { defer: true })
    );
    const [now, setNow] = createSignal(Date.now());
    createEffect(() => {
        if (!running()) return;
        setNow(Date.now());
        const timer = setInterval(() => setNow(Date.now()), 1000);
        onCleanup(() => clearInterval(timer));
    });
    const [asking, setAsking] = createSignal(false);
    const [clearing, setClearing] = createSignal(false);
    const locked = () => busy() || !!playing() || clearing();
    const outcome = () => (prepared()?.id === props.id ? prepared()?.outcome : null);
    const failure = () => {
        const o = outcome();
        return o?.kind === 'failed' ? o.message : null;
    };
    const clear = async () => {
        setAsking(false);
        setClearing(true);
        try {
            await call('shaders_clear', { id: props.id });
            pushBanner({
                id: 'shaders',
                tone: 'neutral',
                text: t('Cache de shaders do {name} limpo.', { name: props.name })
            });
        } catch (error) {
            pushBanner({ id: 'shaders', tone: 'danger', text: String(error) });
        }
        setClearing(false);
        refetch();
    };

    return (
        <Show when={settled(view)?.canPrepare || settled(view)?.cache ? settled(view) : undefined}>
            {(v) => (
                <>
                    <SectionTitle
                        icon={hourglass}
                        actions={
                            <div class="flex gap-2">
                                <Show when={v().cache}>
                                    <Button kind="outline" disabled={locked()} onClick={() => setAsking(true)}>
                                        {clearing() ? t('Limpando…') : t('Limpar cache de shaders')}
                                    </Button>
                                </Show>
                                <Show when={v().canPrepare}>
                                    <Show
                                        when={running()}
                                        fallback={
                                            <Button disabled={locked()} onClick={() => prepareShaders(props.id)}>
                                                {t('Preparar agora')}
                                            </Button>
                                        }
                                    >
                                        {(r) => (
                                            <Button kind="danger" disabled={r().stopping} onClick={stopShaders}>
                                                {r().stopping ? t('Parando…') : t('Parar')}
                                            </Button>
                                        )}
                                    </Show>
                                </Show>
                            </div>
                        }
                    >
                        {t('Shaders')}
                    </SectionTitle>
                    <div class="flex shrink-0 flex-col gap-2 rounded-card p-4 text-sm panel">
                        <Show when={v().canPrepare}>
                            <p>{t('Prepara os shaders antes, para o jogo engasgar menos nas primeiras horas.')}</p>
                            <Show when={v().duration}>
                                <p class="text-soft">
                                    {t('Quanto demora, segundo o autor do port: {duration}', {
                                        duration: t(v().duration ?? '')
                                    })}
                                </p>
                            </Show>
                            <Show when={v().fromSessions}>
                                <p class="text-soft">
                                    {t(
                                        'Este port prepara o que as partidas anteriores anotaram. Antes da primeira partida, pode terminar quase na hora.'
                                    )}
                                </p>
                            </Show>
                        </Show>
                        <Show when={running()}>
                            {(r) => (
                                <div class="flex flex-col gap-2" role="status">
                                    <Show when={r().progress}>
                                        {(p) => (
                                            <>
                                                <Meter value={p().done / p().total} />
                                                <p class="tabular-nums">
                                                    {count(p())}
                                                    <Show when={p().secondsLeft}>
                                                        {(left) =>
                                                            ` ${t('Faltam cerca de {time}.', { time: duration(left() + 59) })}`
                                                        }
                                                    </Show>
                                                </p>
                                            </>
                                        )}
                                    </Show>
                                    <p class="text-soft tabular-nums">
                                        {t('Preparando há {time}. O port pode abrir uma janela por alguns segundos.', {
                                            time: elapsed(Math.max(0, Math.floor((now() - r().since) / 1000)))
                                        })}
                                    </p>
                                </div>
                            )}
                        </Show>
                        <Show when={!running()}>
                            <Show when={outcome()?.kind === 'done'}>
                                <p class="text-ok" role="status">
                                    {t('Shaders preparados.')}
                                </p>
                            </Show>
                            <Show when={outcome()?.kind === 'stopped'}>
                                <p role="status">{t('Preparo parado. Você pode começar de novo quando quiser.')}</p>
                            </Show>
                            <Show when={failure()}>
                                {(message) => (
                                    <p class="text-bad" role="alert">
                                        {message()}
                                    </p>
                                )}
                            </Show>
                            <Show when={v().last}>
                                {(last) => (
                                    <Show
                                        when={last().stale}
                                        fallback={
                                            <p class="text-soft">
                                                {t('Preparado em {date}.', {
                                                    date: day(new Date(last().at * 1000).toISOString())
                                                })}
                                            </p>
                                        }
                                    >
                                        <p>
                                            {t(
                                                'Os shaders podem precisar ser preparados de novo: a versão do port, a placa ou o driver mudou.'
                                            )}
                                        </p>
                                    </Show>
                                )}
                            </Show>
                        </Show>
                    </div>
                    <Show when={asking() && v().cache}>
                        {(cache) => (
                            <Modal
                                title={t('Limpar cache de shaders')}
                                onClose={() => setAsking(false)}
                                actions={
                                    <>
                                        <Button kind="outline" onClick={() => setAsking(false)}>
                                            {t('Cancelar')}
                                        </Button>
                                        <Button kind="danger" disabled={locked()} onClick={clear}>
                                            {t('Limpar')}
                                        </Button>
                                    </>
                                }
                            >
                                <p>
                                    {t(
                                        'Vamos apagar {size} desta pasta. Os saves não são tocados. O port refaz os shaders depois, e o jogo pode engasgar até lá.',
                                        { size: size(cache().size) }
                                    )}
                                </p>
                                <p class="well rounded-field p-3 font-mono text-xs break-all">{cache().path}</p>
                                <Show when={cache().shared.length}>
                                    <p>
                                        {t('Estes ports usam a mesma pasta e também perdem o cache: {ports}.', {
                                            ports: cache().shared.join(', ')
                                        })}
                                    </p>
                                </Show>
                            </Modal>
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
