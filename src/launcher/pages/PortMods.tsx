import { createEffect, createResource, createSignal, For, on, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import { Tag } from '@/components/Tag';
import { Toggle } from '@/components/Toggle';
import pkg from '@/icons/package.svg?raw';
import { compatText, compatTone } from '@/launcher/compat';
import { ModProfiles } from '@/launcher/pages/ModProfiles';
import { busy, launching, launchPort, playing, portEdited, pushBanner, setPage } from '@/launcher/store';
import type { PortModsView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';
import { megabytes } from '@/lib/format';
import { t, tn } from '@/lib/i18n';

/** Mods of one port: on/off for the ones the launcher installed, "works here" and play without mods. */
export function PortMods(props: { id: string; name: string; onRepair: () => void }) {
    const [view, { refetch }] = createResource(
        () => props.id,
        (id) => call<PortModsView>('port_mods', { id })
    );
    createEffect(on([playing, portEdited], () => refetch(), { defer: true }));
    // Um por vez: um segundo clique antes da resposta mandaria o estado antigo de novo.
    const [toggling, setToggling] = createSignal(false);
    const locked = () => !!playing() || busy() || toggling();
    const change = async (key: string, command: string, args: Record<string, unknown>) => {
        setToggling(true);
        try {
            await call(command, args);
        } catch (error) {
            pushBanner({ id: `mod-toggle:${key}`, tone: 'danger', text: reason(error) });
        } finally {
            await refetch();
            setToggling(false);
        }
    };
    const toggle = (mod: string, on: boolean) => change(mod, 'mod_toggle', { id: mod, port: props.id, on });
    let saveProfile = () => {};
    // Same choice as "Jogar" when the port's files changed: open anyway or repair.
    const [changed, setChanged] = createSignal<string | null>(null);
    const playClean = async (force = false) => {
        setChanged(null);
        setChanged(await launchPort(props.id, force, true));
    };

    return (
        <Show
            when={settled(view)?.dir ? settled(view) : undefined}
            fallback={
                <Show when={view.state === 'errored'}>
                    <SectionTitle icon={pkg}>{t('Mods')}</SectionTitle>
                    <Note>{t('Não foi possível ler os mods deste port. {error}', { error: reason(view.error) })}</Note>
                </Show>
            }
        >
            {(v) => (
                <>
                    <SectionTitle
                        icon={pkg}
                        actions={
                            <div class="flex gap-2">
                                <Show when={v().mods.length}>
                                    <Button kind="outline" disabled={locked()} onClick={() => saveProfile()}>
                                        {t('Salvar perfil')}
                                    </Button>
                                </Show>
                                <Button kind="outline" onClick={() => setPage({ name: 'mods' })}>
                                    {t('Ver mods')}
                                </Button>
                                <Button
                                    kind="outline"
                                    disabled={locked() || !v().files}
                                    title={t(
                                        'Guarda a pasta de mods ao lado só nesta partida e devolve quando o jogo fechar. Nada é apagado.'
                                    )}
                                    onClick={() => playClean()}
                                >
                                    {launching() === props.id ? t('Abrindo…') : t('Jogar sem mods')}
                                </Button>
                            </div>
                        }
                    >
                        {t('Mods')}
                    </SectionTitle>
                    <ModProfiles
                        id={props.id}
                        view={v()}
                        locked={locked()}
                        onWorking={setToggling}
                        onDone={async () => await refetch()}
                        ref={(open) => {
                            saveProfile = open;
                        }}
                    />
                    <Show
                        when={v().mods.length}
                        fallback={<Note>{t('Nenhum mod instalado pelo launcher neste port.')}</Note>}
                    >
                        <div class="flex flex-col gap-1.5">
                            <For each={v().mods}>
                                {(m) => (
                                    <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-2 text-sm panel">
                                        <span class="flex min-w-0 flex-1 flex-col gap-0.5">
                                            <span class="truncate">
                                                <b class="text-strong">{m.name}</b>
                                                <Show
                                                    when={m.fromPc}
                                                    fallback={<span class="ml-2 text-xs text-soft">{m.tag}</span>}
                                                >
                                                    <span class="ml-2">
                                                        <Tag tone="plain">{t('do PC')}</Tag>
                                                    </span>
                                                </Show>
                                                <Show when={m.off}>
                                                    <span class="ml-2 text-xs text-soft">{t('desligado')}</span>
                                                </Show>
                                            </span>
                                            <Show when={!m.fromPc}>
                                                <span class={`text-xs ${compatTone(m.compat)}`}>
                                                    {compatText(m.compat, props.name)}
                                                </span>
                                            </Show>
                                        </span>
                                        <Toggle
                                            label={t('Ligar {name}', { name: m.name })}
                                            checked={!m.off}
                                            disabled={locked()}
                                            onChange={(on) => toggle(m.id, on)}
                                        />
                                    </div>
                                )}
                            </For>
                        </div>
                    </Show>
                    <Show when={v().parked}>
                        <Note>
                            {t('Os mods estão guardados por uma partida sem mods. Voltam quando o jogo fechar.')}
                        </Note>
                    </Show>
                    <Show when={v().others.length}>
                        <Note>
                            {t(
                                'Estes arquivos da pasta de mods não vieram do launcher: não sabemos de onde são. Desligar acrescenta .off ao nome. Nada é apagado.'
                            )}
                        </Note>
                        <div class="flex flex-col gap-1.5">
                            <For each={v().others}>
                                {(f) => (
                                    <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-2 text-sm panel">
                                        <span class="min-w-0 flex-1 truncate" title={f.name}>
                                            <b class="text-strong">{f.name}</b>
                                            <Show when={f.off}>
                                                <span class="ml-2 text-xs text-soft">{t('desligado')}</span>
                                            </Show>
                                        </span>
                                        <span class="text-xs text-soft tabular-nums">{megabytes(f.size)}</span>
                                        <Toggle
                                            label={t('Ligar {name}', { name: f.name })}
                                            checked={!f.off}
                                            disabled={locked()}
                                            onChange={(on) =>
                                                change(f.name, 'port_file_toggle', { id: props.id, name: f.name, on })
                                            }
                                        />
                                    </div>
                                )}
                            </For>
                        </div>
                    </Show>
                    <Show when={!v().parked && v().files > v().mods.reduce((n, m) => n + m.files, 0)}>
                        <Note>
                            {tn(
                                v().files,
                                'A pasta mods tem 1 arquivo. Jogar sem mods guarda a pasta inteira durante a partida.',
                                'A pasta mods tem {n} arquivos. Jogar sem mods guarda a pasta inteira durante a partida.'
                            )}
                        </Note>
                    </Show>
                    <Show when={changed()}>
                        {(text) => (
                            <Modal
                                title={t('Arquivos do port alterados')}
                                onClose={() => setChanged(null)}
                                actions={
                                    <>
                                        <Button kind="outline" onClick={() => playClean(true)}>
                                            {t('Abrir mesmo assim')}
                                        </Button>
                                        <Button
                                            onClick={() => {
                                                setChanged(null);
                                                props.onRepair();
                                            }}
                                        >
                                            {t('Reparar')}
                                        </Button>
                                    </>
                                }
                            >
                                <p>{text()}</p>
                                <p>{t('Reparar baixa a mesma versão de novo e confere o SHA-256.')}</p>
                            </Modal>
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
