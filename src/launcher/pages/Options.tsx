import { createEffect, createResource, For, on, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import { Segmented } from '@/components/Segmented';
import settings from '@/icons/settings.svg?raw';
import { boot, copyText, playing, portEdited, pushBanner } from '@/launcher/store';
import type { CommandView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { t } from '@/lib/i18n';

const DEFAULT = '';

/** Launch options the port's author documents, and the exact line "Jogar" runs. */
export function LaunchOptions(props: { id: string }) {
    const [view, { mutate, refetch }] = createResource(
        () => props.id,
        (id) => call<CommandView>('port_command', { id })
    );
    createEffect(on([() => boot()?.settings.installs, portEdited], () => refetch(), { defer: true }));
    const choose = async (key: string, value: string) => {
        try {
            mutate(
                await call<CommandView>('set_option', { id: props.id, key, value: value === DEFAULT ? null : value })
            );
        } catch (error) {
            pushBanner({ id: `option:${props.id}`, tone: 'danger', text: reason(error) });
        }
    };

    return (
        <Show
            when={settled(view)}
            fallback={
                <Show when={view.state === 'errored'}>
                    <SectionTitle icon={settings}>{t('Opções de lançamento')}</SectionTitle>
                    <Note>
                        {t('Não foi possível ler as opções deste port. {error}', { error: reason(view.error) })}
                    </Note>
                </Show>
            }
        >
            {(v) => (
                <>
                    <SectionTitle icon={settings}>{t('Opções de lançamento')}</SectionTitle>
                    <Show
                        when={v().options.length}
                        fallback={<Note>{t('O autor não documenta opções por variável ou argumento.')}</Note>}
                    >
                        <div class="flex flex-col gap-1.5">
                            <For each={v().options}>
                                {(o) => (
                                    <div class="flex shrink-0 flex-col gap-2 rounded-field px-4 py-3 text-sm panel">
                                        <span class="flex min-w-0 items-baseline gap-3">
                                            <b class="shrink-0 text-strong">{t(o.label)}</b>
                                            <span class="truncate font-mono text-xs text-soft">
                                                {t('{name} · fonte: {source}', {
                                                    name: o.kind === 'flag' ? t('argumento') : o.name,
                                                    source: o.source
                                                })}
                                            </span>
                                        </span>
                                        <div class="w-fit max-w-full">
                                            <Segmented
                                                items={[
                                                    { value: DEFAULT, label: t('Padrão') },
                                                    ...o.values.map((c) => ({ value: c.value, label: t(c.label) }))
                                                ]}
                                                active={v().chosen[o.key] ?? DEFAULT}
                                                disabled={!!playing()}
                                                onSelect={(value) => choose(o.key, value)}
                                            />
                                        </div>
                                        <Show when={o.help}>
                                            <span class="text-xs text-soft">{t(o.help ?? '')}</span>
                                        </Show>
                                    </div>
                                )}
                            </For>
                        </div>
                        <Note>
                            {playing()
                                ? t('Feche o jogo para mudar as opções.')
                                : t(
                                      'Só opções que o README ou a documentação do autor descrevem. Padrão = o port decide.'
                                  )}
                        </Note>
                    </Show>
                    <Show when={v().text}>
                        {(text) => (
                            <div class="flex shrink-0 flex-col gap-2">
                                <div class="flex items-center justify-between text-xs text-soft">
                                    <span>{t('O que o botão Jogar executa:')}</span>
                                    <Button kind="outline" onClick={() => copyText(text(), t('Comando copiado.'))}>
                                        {t('Copiar')}
                                    </Button>
                                </div>
                                <pre class="overflow-x-auto whitespace-pre-wrap break-all well rounded-field p-3 font-mono text-xs text-soft">
                                    {text()}
                                </pre>
                            </div>
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
