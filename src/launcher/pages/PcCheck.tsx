import { createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import check from '@/icons/checkmark-circle-02.svg?raw';
import alert from '@/icons/circle-alert.svg?raw';
import info from '@/icons/info.svg?raw';
import type { PcCheck as Item } from '@/launcher/types';
import { call, reason } from '@/lib/api';
import { t } from '@/lib/i18n';

const LOOK = {
    ok: { icon: check, tone: 'text-ok' },
    warn: { icon: alert, tone: 'text-warn' },
    bad: { icon: alert, tone: 'text-bad' },
    info: { icon: info, tone: 'text-soft' }
};

/** "Checar meu PC": read only, nothing on the PC is changed. */
export function PcCheck() {
    const [items, setItems] = createSignal<Item[] | null>(null);
    const [busy, setBusy] = createSignal(false);
    const [error, setError] = createSignal<string | null>(null);
    const run = async () => {
        setBusy(true);
        setError(null);
        try {
            setItems(await call<Item[]>('pc_check'));
        } catch (e) {
            setError(reason(e));
        } finally {
            setBusy(false);
        }
    };

    return (
        <div class="flex flex-col gap-1.5">
            <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                <span class="flex flex-col gap-1">
                    <span class="text-sm text-ink">{t('Checar meu PC')}</span>
                    <span class="text-xs text-soft">
                        {t(
                            'Windows, placa e driver de vídeo, memória e discos. Só leitura: o launcher não muda nada no PC.'
                        )}
                    </span>
                </span>
                <Button kind="outline" disabled={busy()} onClick={run}>
                    {busy() ? t('Checando…') : items() ? t('Checar de novo') : t('Checar')}
                </Button>
            </div>
            <Show when={error()}>{(e) => <p class="text-sm text-bad">{e()}</p>}</Show>
            <For each={items() ?? []}>
                {(item) => (
                    <div class="flex items-start gap-3 rounded-field px-4 py-3 text-sm panel">
                        <Glyph
                            svg={LOOK[item.status].icon}
                            class={`mt-0.5 size-4 shrink-0 ${LOOK[item.status].tone}`}
                        />
                        <span class="flex min-w-0 flex-col gap-0.5">
                            <span>
                                <b class="text-strong">{item.label}</b>
                                <span class="ml-2 text-soft">{item.value}</span>
                            </span>
                            <Show when={item.help}>
                                <span class="text-xs text-soft">{item.help}</span>
                            </Show>
                        </span>
                    </div>
                )}
            </For>
        </div>
    );
}
