import { createResource, createSignal, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { SectionTitle } from '@/components/SectionTitle';
import rocket from '@/icons/rocket.svg?raw';
import { copyText, pushBanner } from '@/launcher/store';
import type { ShortcutInfo } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { t } from '@/lib/i18n';

/** Desktop shortcut that opens this port through the launcher, and the same line for Steam. */
export function Shortcut(props: { id: string; name: string }) {
    const [info] = createResource(
        () => props.id,
        (id) => call<ShortcutInfo>('shortcut_info', { id })
    );
    const [saving, setSaving] = createSignal(false);
    const create = async () => {
        setSaving(true);
        try {
            const path = await call<string>('shortcut_create', { id: props.id });
            pushBanner({ id: `shortcut:${props.id}`, tone: 'success', text: t('Atalho criado: {path}', { path }) });
        } catch (error) {
            pushBanner({ id: `shortcut:${props.id}`, tone: 'danger', text: reason(error) });
        } finally {
            setSaving(false);
        }
    };
    const line = (label: string, value: string, done: string) => (
        <div class="flex items-center gap-3">
            <span class="w-24 shrink-0 text-soft">{label}</span>
            <code class="well min-w-0 flex-1 truncate rounded-field px-3 py-2 font-mono text-xs" title={value}>
                {value}
            </code>
            <Button kind="outline" class="w-24" onClick={() => copyText(value, done)}>
                {t('Copiar')}
            </Button>
        </div>
    );

    return (
        <>
            <SectionTitle
                icon={rocket}
                actions={
                    <Button kind="outline" disabled={saving()} onClick={create}>
                        {saving() ? t('Criando…') : t('Criar atalho')}
                    </Button>
                }
            >
                {t('Atalho')}
            </SectionTitle>
            <div class="flex shrink-0 flex-col gap-2 rounded-card p-4 text-sm panel">
                <p class="text-soft">
                    {t(
                        '"Criar atalho" põe "Jogar {name}" na área de trabalho. Ele abre o launcher, faz as mesmas conferências do botão Jogar e abre o port.',
                        { name: props.name }
                    )}
                </p>
                <Show when={settled(info)}>
                    {(i) => (
                        <>
                            <p class="text-soft">
                                {t(
                                    'Na Steam: Adicionar um jogo não Steam, escolha o programa e cole os parâmetros em Propriedades > Opções de inicialização.'
                                )}
                            </p>
                            {line(t('Programa'), i().exe, t('Caminho copiado.'))}
                            {line(t('Parâmetros'), i().args, t('Parâmetros copiados.'))}
                        </>
                    )}
                </Show>
            </div>
        </>
    );
}
