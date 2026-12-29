import { createResource, createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import {
    boot,
    busy,
    installPort,
    launchPort,
    playing,
    pushBanner,
    rollbackPort,
    setExeChanged,
    setPortEdited
} from '@/launcher/store';
import type { SinceView, Undo } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { t } from '@/lib/i18n';

/** Inside the crash block: what changed since the port last worked. Facts and the way back, no blame. */
export function Since(props: { id: string }) {
    const [view, { refetch }] = createResource(
        // Read again when an install or a setting changes what "now" is.
        () => ({ id: props.id, settings: boot()?.settings }),
        (from) => call<SinceView>('crash_changes', { id: from.id })
    );
    const [working, setWorking] = createSignal(false);
    const locked = () => working() || busy() || !!playing();
    const undo = async (u: Undo) => {
        setWorking(true);
        try {
            if (u.do === 'rollback') await rollbackPort(props.id);
            else if (u.do === 'install') await installPort(props.id, u.tag);
            else if (u.do === 'mod') await call('mod_toggle', { id: u.id, port: props.id, on: u.on });
            else await call('set_option', { id: props.id, key: u.key, value: u.value });
            setPortEdited((n) => n + 1);
            await refetch();
        } catch (error) {
            pushBanner({ id: `since:${props.id}`, tone: 'danger', text: reason(error) });
        } finally {
            setWorking(false);
        }
    };
    const playClean = async () => {
        const changed = await launchPort(props.id, false, true);
        if (changed) setExeChanged({ id: props.id, text: changed, noMods: true });
    };

    return (
        <Show when={settled(view)}>
            {(v) => (
                <>
                    <Show when={v().changes.length}>
                        <div class="flex basis-full flex-col gap-1.5 pl-8">
                            <b class="text-strong">{t('Mudou desde a última vez que funcionou')}</b>
                            <For each={v().changes}>
                                {(c) => (
                                    <div class="flex min-h-10 items-center gap-3">
                                        <span class="min-w-0 flex-1">{c.text}</span>
                                        <Show when={c.undo}>
                                            {(u) => (
                                                <Button kind="outline" disabled={locked()} onClick={() => undo(u())}>
                                                    {c.button}
                                                </Button>
                                            )}
                                        </Show>
                                    </div>
                                )}
                            </For>
                        </div>
                    </Show>
                    <Show when={v().offerNoMods}>
                        <div class="flex basis-full items-center gap-3 pl-8">
                            <span class="min-w-0 flex-1">
                                {t(
                                    'Duas quedas seguidas sem nada ter mudado. Dá para abrir uma vez sem os mods; nada é apagado.'
                                )}
                            </span>
                            <Button kind="outline" disabled={locked()} onClick={playClean}>
                                {t('Jogar sem mods')}
                            </Button>
                        </div>
                    </Show>
                </>
            )}
        </Show>
    );
}
