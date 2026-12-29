import { createMemo, createResource, createSignal, For, onCleanup, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import { Toggle } from '@/components/Toggle';
import { busy as anyBusy, playing, pushBanner } from '@/launcher/store';
import type { KeyChange, KeyRow, KeysView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { t } from '@/lib/i18n';

const LABEL: Record<string, string> = {
    Mouse1: /* t */ 'Mouse esquerdo',
    Mouse2: /* t */ 'Mouse direito',
    Mouse3: /* t */ 'Mouse do meio',
    Mouse4: /* t */ 'Mouse lateral 1',
    Mouse5: /* t */ 'Mouse lateral 2',
    Space: /* t */ 'Espaço',
    Up: /* t */ 'Seta para cima',
    Down: /* t */ 'Seta para baixo',
    Left: /* t */ 'Seta esquerda',
    Right: /* t */ 'Seta direita'
};
const shown = (keys: string[]) => keys.map((k) => (LABEL[k] ? t(LABEL[k]) : k)).join(', ') || t('Sem tecla');

// Botões do navegador (0 esquerdo, 1 meio, 2 direito, 3 voltar, 4 avançar) para os códigos do Windows.
const MOUSE_VK = [1, 4, 2, 5, 6];

/** Espera a próxima tecla ou botão do mouse. Esc fecha a janela e não muda nada. */
function Capture(props: { label: string; onKey: (vk: number) => void; onClose: () => void }) {
    const key = (event: KeyboardEvent) => {
        event.preventDefault();
        event.stopPropagation();
        if (!event.repeat && event.key !== 'Escape' && event.keyCode) props.onKey(event.keyCode);
    };
    window.addEventListener('keydown', key, true);
    onCleanup(() => window.removeEventListener('keydown', key, true));
    return (
        <Modal
            title={props.label}
            onClose={props.onClose}
            actions={
                <Button kind="outline" onClick={props.onClose}>
                    {t('Cancelar')}
                </Button>
            }
        >
            {/* biome-ignore lint/a11y/noStaticElementInteractions: área que recebe o botão do mouse; o teclado vale na janela toda. */}
            <div
                class="well grid h-28 cursor-pointer select-none place-items-center rounded-field px-4 text-center"
                onMouseDown={(event) => {
                    event.preventDefault();
                    const vk = MOUSE_VK[event.button];
                    if (vk) props.onKey(vk);
                }}
                onMouseUp={(event) => event.preventDefault()}
                onContextMenu={(event) => event.preventDefault()}
            >
                {t('Aperte uma tecla, ou clique aqui com um botão do mouse. Esc cancela.')}
            </div>
        </Modal>
    );
}

/** "Teclas" de um port: só aparece para os que documentam o formato do arquivo. */
export function Keys(props: { id: string }) {
    const [view, { mutate, refetch }] = createResource(
        () => props.id,
        (id) => call<KeysView | null>('keys_view', { id })
    );
    const [open, setOpen] = createSignal(false);
    const [saving, setSaving] = createSignal(false);
    const [capturing, setCapturing] = createSignal<KeyRow | null>(null);
    const locked = () => saving() || playing() !== null || anyBusy();

    const send = async (change: KeyChange) => {
        setSaving(true);
        try {
            mutate(await call<KeysView>('keys_change', { id: props.id, change }));
            pushBanner({ id: `keys:${props.id}`, tone: 'success', text: t('Teclas salvas.') });
        } catch (error) {
            pushBanner({ id: `keys:${props.id}`, tone: 'danger', text: reason(error) });
            refetch();
        } finally {
            setSaving(false);
        }
    };

    // Ação -> outras do mesmo grupo que usam uma das mesmas teclas.
    const repeated = createMemo(() => {
        const rows = settled(view)?.rows ?? [];
        return new Map(
            rows.map((row) => [
                row.id,
                rows
                    .filter((o) => o.id !== row.id && o.group === row.group && o.keys.some((k) => row.keys.includes(k)))
                    .map((o) => o.label)
            ])
        );
    });

    return (
        <Show
            when={settled(view)}
            fallback={
                <Show when={view.state === 'errored'}>
                    <SectionTitle>{t('Teclas')}</SectionTitle>
                    <Note>
                        {t('Não foi possível ler as teclas deste port. {error}', { error: reason(view.error) })}
                    </Note>
                </Show>
            }
        >
            {(v) => (
                <>
                    <SectionTitle
                        actions={
                            <Button
                                kind="outline"
                                onClick={() => {
                                    if (!open()) refetch();
                                    setOpen(!open());
                                }}
                            >
                                {open() ? t('Fechar') : t('Mudar teclas')}
                            </Button>
                        }
                    >
                        {t('Teclas')}
                    </SectionTitle>
                    <Show when={open()}>
                        <Show when={v().note}>
                            <Note>{v().note}</Note>
                        </Show>
                        <Show when={v().shared.length}>
                            <Note>
                                {t('Vale também para: {ports}. Eles leem o mesmo arquivo de teclas.', {
                                    ports: v().shared.join(', ')
                                })}
                            </Note>
                        </Show>
                        <p class="shrink-0 truncate text-xs text-soft" title={v().path}>
                            {t('Arquivo: {path}', { path: v().path })}
                        </p>
                        <Show when={!v().exists}>
                            <p class="shrink-0 text-sm text-ink">
                                {t(
                                    'O arquivo de teclas ainda não existe. Abra o port, mude qualquer opção de controles no menu dele e volte aqui.'
                                )}
                            </p>
                        </Show>
                        <Show when={v().problem}>{(text) => <p class="shrink-0 text-sm text-bad">{text()}</p>}</Show>
                        <Show when={v().rows.length}>
                            <Show when={v().sensitivity}>
                                {(range) => (
                                    <label class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-1.5 text-sm panel">
                                        <span class="min-w-0 flex-1 text-strong">{t('Sensibilidade do mouse')}</span>
                                        <input
                                            type="number"
                                            class="well h-10 w-28 rounded-field px-3 text-right tabular-nums"
                                            min={range().min}
                                            max={range().max}
                                            step={range().max > 1 ? 0.1 : 0.005}
                                            value={v().sensitivityValue ?? ''}
                                            disabled={locked()}
                                            onChange={(event) => {
                                                const value = event.currentTarget.valueAsNumber;
                                                if (Number.isFinite(value)) send({ type: 'sensitivity', value });
                                            }}
                                        />
                                    </label>
                                )}
                            </Show>
                            <Show when={v().invert !== null}>
                                <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-1.5 text-sm panel">
                                    <span class="min-w-0 flex-1 text-strong">
                                        {t('Inverter o eixo vertical do mouse')}
                                    </span>
                                    <Toggle
                                        label={t('Inverter o eixo vertical do mouse')}
                                        checked={v().invert === true}
                                        disabled={locked()}
                                        onChange={(value) => send({ type: 'invert', value })}
                                    />
                                </div>
                            </Show>
                            <div class="flex flex-col gap-1.5">
                                <For each={v().rows}>
                                    {(row) => (
                                        <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-1.5 text-sm panel">
                                            <span class="flex min-w-0 flex-1 flex-col">
                                                <b class="text-strong">{t(row.label)}</b>
                                                <Show when={repeated().get(row.id)?.length}>
                                                    <span class="text-xs text-bad">
                                                        {t('Mesma tecla de: {actions}', {
                                                            actions: (repeated().get(row.id) ?? [])
                                                                .map((a) => t(a))
                                                                .join(', ')
                                                        })}
                                                    </span>
                                                </Show>
                                            </span>
                                            <Button
                                                kind="outline"
                                                class="w-48 overflow-hidden"
                                                title={t('Mudar: {keys}', { keys: shown(row.keys) })}
                                                disabled={locked()}
                                                onClick={() => setCapturing(row)}
                                            >
                                                <span class="truncate">{shown(row.keys)}</span>
                                            </Button>
                                            <Button
                                                kind="outline"
                                                disabled={locked() || !row.keys.length}
                                                onClick={() => send({ type: 'clear', action: row.id })}
                                            >
                                                {t('Limpar')}
                                            </Button>
                                            <Button
                                                kind="outline"
                                                title={t('Padrão: {keys}', { keys: shown(row.default) })}
                                                disabled={locked() || row.keys.join() === row.default.join()}
                                                onClick={() => send({ type: 'default', action: row.id })}
                                            >
                                                {t('Padrão')}
                                            </Button>
                                        </div>
                                    )}
                                </For>
                            </div>
                        </Show>
                    </Show>
                    <Show when={capturing()}>
                        {(row) => (
                            <Capture
                                label={t(row().label)}
                                onClose={() => setCapturing(null)}
                                onKey={(vk) => {
                                    // Lido antes de fechar: fechar encerra o <Show> que segura row().
                                    const action = row().id;
                                    setCapturing(null);
                                    send({ type: 'bind', action, vk });
                                }}
                            />
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
