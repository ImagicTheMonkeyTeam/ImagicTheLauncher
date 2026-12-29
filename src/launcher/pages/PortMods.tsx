import { createEffect, createResource, createSignal, For, on, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { SectionTitle } from '@/components/SectionTitle';
import { Tag } from '@/components/Tag';
import { Toggle } from '@/components/Toggle';
import pkg from '@/icons/package.svg?raw';
import { compatText, compatTone } from '@/launcher/compat';
import { busy, launching, launchPort, playing, portEdited, pushBanner, setPage } from '@/launcher/store';
import type { PortModsView } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';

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
    const toggle = async (mod: string, on: boolean) => {
        setToggling(true);
        try {
            await call('mod_toggle', { id: mod, port: props.id, on });
            await refetch();
        } catch (error) {
            pushBanner({ id: `mod-toggle:${mod}`, tone: 'danger', text: reason(error) });
        } finally {
            setToggling(false);
        }
    };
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
                    <SectionTitle icon={pkg}>Mods</SectionTitle>
                    <Note>Não foi possível ler os mods deste port. {reason(view.error)}</Note>
                </Show>
            }
        >
            {(v) => (
                <>
                    <SectionTitle
                        icon={pkg}
                        actions={
                            <div class="flex gap-2">
                                <Button kind="outline" onClick={() => setPage({ name: 'mods' })}>
                                    Ver mods
                                </Button>
                                <Button
                                    kind="outline"
                                    disabled={locked() || !v().files}
                                    title="Guarda a pasta de mods ao lado só nesta partida e devolve quando o jogo fechar. Nada é apagado."
                                    onClick={() => playClean()}
                                >
                                    {launching() === props.id ? 'Abrindo…' : 'Jogar sem mods'}
                                </Button>
                            </div>
                        }
                    >
                        Mods
                    </SectionTitle>
                    <Show when={v().mods.length} fallback={<Note>Nenhum mod instalado pelo launcher neste port.</Note>}>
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
                                                        <Tag tone="plain">do PC</Tag>
                                                    </span>
                                                </Show>
                                                <Show when={m.off}>
                                                    <span class="ml-2 text-xs text-soft">desligado</span>
                                                </Show>
                                            </span>
                                            <Show when={!m.fromPc}>
                                                <span class={`text-xs ${compatTone(m.compat)}`}>
                                                    {compatText(m.compat, props.name)}
                                                </span>
                                            </Show>
                                        </span>
                                        <Toggle
                                            label={`Ligar ${m.name}`}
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
                        <Note>Os mods estão guardados por uma partida sem mods. Voltam quando o jogo fechar.</Note>
                    </Show>
                    <Show when={!v().parked && v().files > v().mods.reduce((n, m) => n + m.files, 0)}>
                        <Note>
                            A pasta mods tem {v().files} arquivos. Ligar e desligar vale só para os que o launcher
                            instalou; Jogar sem mods guarda a pasta inteira durante a partida.
                        </Note>
                    </Show>
                    <Show when={changed()}>
                        {(text) => (
                            <Modal
                                title="Arquivos do port alterados"
                                onClose={() => setChanged(null)}
                                actions={
                                    <>
                                        <Button kind="outline" onClick={() => playClean(true)}>
                                            Abrir mesmo assim
                                        </Button>
                                        <Button
                                            onClick={() => {
                                                setChanged(null);
                                                props.onRepair();
                                            }}
                                        >
                                            Reparar
                                        </Button>
                                    </>
                                }
                            >
                                <p>{text()}</p>
                                <p>Reparar baixa a mesma versão de novo e confere o SHA-256.</p>
                            </Modal>
                        )}
                    </Show>
                </>
            )}
        </Show>
    );
}
