import { createResource, Show } from 'solid-js';
import { call, settled } from '@/lib/api';
import { locale, t } from '@/lib/i18n';

type Progress = { name: string | null; percent: number | null; saved: number };

/** O save de história mais recente de um port, como o cabeçalho dele diz; sem isso, nada aparece. */
export function SaveProgress(props: { id: string; class?: string }) {
    const [progress] = createResource(
        () => props.id,
        (id) => call<Progress | null>('saves_progress', { id })
    );
    return (
        <Show when={settled(progress)}>
            {(p) => (
                <p class={`shrink-0 text-ink tabular-nums ${props.class ?? 'text-sm'}`}>
                    {t('Último save: {info}', {
                        info: [
                            p().name,
                            p().percent?.toLocaleString(locale(), {
                                maximumFractionDigits: 1,
                                style: 'unit',
                                unit: 'percent'
                            }),
                            new Date(p().saved * 1000).toLocaleString(locale(), {
                                dateStyle: 'short',
                                timeStyle: 'short'
                            })
                        ]
                            .filter(Boolean)
                            .join(' · ')
                    })}
                </p>
            )}
        </Show>
    );
}
