import { getCurrentWindow } from '@tauri-apps/api/window';
import { For, Show } from 'solid-js';
import { inTauri } from '@/lib/api';
import { t } from '@/lib/i18n';

const BUTTONS = [
    { label: /* t */ 'Minimizar', path: 'M5 12h14', run: () => getCurrentWindow().minimize(), danger: false },
    {
        label: /* t */ 'Maximizar',
        path: 'M6 6h12v12H6z',
        run: () => getCurrentWindow().toggleMaximize(),
        danger: false
    },
    { label: /* t */ 'Fechar', path: 'M18 6 6 18M6 6l12 12', run: () => getCurrentWindow().close(), danger: true }
];

/** The window has no Windows title bar: this strip on top drags it and holds its buttons. */
export function WindowBar() {
    return (
        <div data-tauri-drag-region data-nopad class="absolute inset-x-0 top-0 z-[60] flex h-gutter justify-end">
            <Show when={inTauri}>
                <For each={BUTTONS}>
                    {(b) => (
                        <button
                            type="button"
                            aria-label={t(b.label)}
                            title={t(b.label)}
                            class="grid h-full w-12 cursor-pointer place-items-center text-soft transition hover:text-ink"
                            classList={{ 'hover:bg-bad hover:text-strong': b.danger, 'hover:bg-lift': !b.danger }}
                            onClick={() => void b.run()}
                        >
                            <svg viewBox="0 0 24 24" class="size-4" fill="none" aria-hidden="true">
                                <path
                                    d={b.path}
                                    stroke="currentColor"
                                    stroke-width="1.5"
                                    stroke-linecap="round"
                                    stroke-linejoin="round"
                                />
                            </svg>
                        </button>
                    )}
                </For>
            </Show>
        </div>
    );
}
