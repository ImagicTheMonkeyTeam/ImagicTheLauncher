import { For, Show } from 'solid-js';
import { padInUse, padSearch } from '@/lib/gamepad';
import { t } from '@/lib/i18n';

const HINTS = [
    { keys: 'A', label: /* t */ 'Acionar' },
    { keys: 'B', label: /* t */ 'Voltar' },
    { keys: 'Y', label: /* t */ 'Buscar' },
    { keys: 'LB RB', label: /* t */ 'Página' },
    { keys: 'LT RT', label: /* t */ 'Rolar' }
];

/** Which button does what, only while a controller is in use. It sits in the bottom margin, over nothing. */
export const PadHints = () => (
    <Show when={padInUse()}>
        <div
            aria-hidden="true"
            class="pointer-events-none absolute right-gutter bottom-1 z-[55] flex h-6 animate-appear items-center gap-4 rounded-field border border-line bg-panel px-3 text-caption text-soft"
        >
            <For each={HINTS.filter((h) => h.keys !== 'Y' || padSearch())}>
                {(hint) => (
                    <span class="flex items-center gap-1.5">
                        <span class="rounded-tag bg-lift px-1.5 font-semibold text-ink">{hint.keys}</span>
                        {t(hint.label)}
                    </span>
                )}
            </For>
        </div>
    </Show>
);
