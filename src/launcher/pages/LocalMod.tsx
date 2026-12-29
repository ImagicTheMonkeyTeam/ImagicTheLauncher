import { createResource, createSignal, For, Match, Show, Switch } from 'solid-js';
import { Portal } from 'solid-js/web';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Segmented } from '@/components/Segmented';
import { Tag } from '@/components/Tag';
import { Toggle } from '@/components/Toggle';
import { boot, busy, playing, portName, pushBanner } from '@/launcher/store';
import type { LocalInstalled, LocalPreview, ModsView, PickedMod } from '@/launcher/types';
import { call, reason, settled } from '@/lib/api';

/** "Instalar de um arquivo": pick, choose the port, see where each file goes, confirm. */
export function InstallFromFile(props: { onDone: () => void }) {
    const [picked, setPicked] = createSignal<PickedMod | null>(null);
    const [port, setPort] = createSignal('');
    const [working, setWorking] = createSignal<'pick' | 'install' | null>(null);
    const [preview] = createResource(
        () => (picked() && port() ? { port: port(), file: picked() } : null),
        (from) => call<LocalPreview>('modfile_preview', { port: from.port })
    );
    const pick = async () => {
        setWorking('pick');
        try {
            const found = await call<PickedMod | null>('modfile_pick');
            if (found) {
                const selected = found.ports.find((p) => p.id === boot()?.settings.selected) ?? found.ports[0];
                setPort(selected.id);
                setPicked(found);
            }
        } catch (error) {
            pushBanner({ id: 'modfile', tone: 'danger', text: reason(error) });
        } finally {
            setWorking(null);
        }
    };
    const install = async () => {
        setWorking('install');
        try {
            const done = await call<LocalInstalled>('modfile_install', { port: port() });
            const text = `${done.name} instalado no ${portName(port())}.`;
            // Waits for the person when something of theirs was left in place.
            pushBanner(
                done.kept.length
                    ? {
                          id: 'modfile',
                          tone: 'primary',
                          text: `${text} Mantivemos a sua configuração: ${done.kept.join(', ')}.`
                      }
                    : { id: 'modfile', tone: 'success', text }
            );
            setPicked(null);
            props.onDone();
        } catch (error) {
            pushBanner({ id: 'modfile', tone: 'danger', text: reason(error) });
        } finally {
            setWorking(null);
        }
    };

    return (
        <>
            <Button kind="outline" disabled={!!working() || busy() || !!playing()} onClick={pick}>
                {working() === 'pick' ? 'Escolhendo…' : 'Instalar de um arquivo'}
            </Button>
            {/* Outside the page header, which would otherwise be what the dialog centers on. */}
            <Portal>
                <Show when={picked()}>
                    {(file) => (
                        <Modal
                            title="Instalar de um arquivo"
                            onClose={() => working() !== 'install' && setPicked(null)}
                            actions={
                                <>
                                    <Button kind="outline" disabled={!!working()} onClick={() => setPicked(null)}>
                                        Cancelar
                                    </Button>
                                    <Button
                                        disabled={!!working() || !settled(preview) || busy() || !!playing()}
                                        onClick={install}
                                    >
                                        {working() === 'install' ? 'Instalando…' : 'Instalar'}
                                    </Button>
                                </>
                            }
                        >
                            <p class="break-all text-ink">{file().file}</p>
                            <Show when={file().ports.length > 1}>
                                <Segmented
                                    items={file().ports.map((p) => ({ value: p.id, label: p.name }))}
                                    active={port()}
                                    onSelect={setPort}
                                />
                            </Show>
                            <Switch>
                                <Match when={preview.state === 'errored'}>
                                    <p class="text-bad">{reason(preview.error)}</p>
                                </Match>
                                <Match when={!settled(preview)}>
                                    <p>Lendo o arquivo…</p>
                                </Match>
                                <Match when={settled(preview)}>
                                    {(p) => (
                                        <div class="flex max-h-[28vh] flex-col gap-2 overflow-y-auto">
                                            <span>Grava em {portName(port())}:</span>
                                            <For each={p().files}>
                                                {(f) => (
                                                    <div class="flex flex-col gap-1">
                                                        <code class="well rounded-field px-3 py-2 font-mono text-xs break-all text-ink">
                                                            {f.dest}
                                                        </code>
                                                        <Show when={f.keeps}>
                                                            <span class="text-ok">
                                                                Você mudou este arquivo. O seu fica como está.
                                                            </span>
                                                        </Show>
                                                        <Show when={f.replaces && !f.keeps}>
                                                            <span class="text-warn">
                                                                Substitui o arquivo que já está aí. Ele volta quando
                                                                você remover o mod.
                                                            </span>
                                                        </Show>
                                                    </div>
                                                )}
                                            </For>
                                            <Show when={p().leftOut.length}>
                                                <span class="break-all">
                                                    Ficam de fora (o port não carrega): {p().leftOut.join(', ')}
                                                </span>
                                            </Show>
                                        </div>
                                    )}
                                </Match>
                            </Switch>
                            <p class="text-warn">
                                O launcher não sabe de onde veio este arquivo. Mod é programa que roda no seu PC: só
                                instale se confiar em quem fez. Ele não recebe atualização automática.
                            </p>
                        </Modal>
                    )}
                </Show>
            </Portal>
        </>
    );
}

/** The mods of `port` that came from a file on this PC. */
export function LocalMods(props: { view: ModsView; port: string; onDone: () => void }) {
    const [working, setWorking] = createSignal<string | null>(null);
    const [removing, setRemoving] = createSignal<{ id: string; name: string } | null>(null);
    const mine = () =>
        Object.entries(props.view.installs)
            .filter(([key, m]) => m.fromPc && key.startsWith(`${props.port}/`))
            .map(([key, m]) => ({ ...m, id: key.slice(props.port.length + 1), name: m.fromPc ?? '' }));
    const act = async (id: string, command: 'mod_remove' | 'mod_toggle', on?: boolean) => {
        setWorking(id);
        try {
            await call(command, { id, port: props.port, on });
            props.onDone();
        } catch (error) {
            pushBanner({ id: `mod-err:${id}`, tone: 'danger', text: reason(error) });
        } finally {
            setWorking(null);
        }
    };
    const locked = () => !!working() || busy() || !!playing();

    return (
        <>
            <For each={mine()}>
                {(m) => (
                    <article class="col-span-2 flex min-h-16 items-center gap-3 rounded-card px-4 py-3 text-sm panel">
                        <h2 class="min-w-0 truncate text-base heading">{m.name}</h2>
                        <Tag tone="plain">do PC</Tag>
                        <span class="flex-1 text-xs text-soft">
                            {1 + m.extra.length} {m.extra.length ? 'arquivos' : 'arquivo'} no {portName(props.port)}
                            {m.off ? ' · desligado' : ''}
                        </span>
                        <Toggle
                            label={`Ligar ${m.name}`}
                            checked={!m.off}
                            disabled={locked()}
                            onChange={(on) => act(m.id, 'mod_toggle', on)}
                        />
                        <Button kind="danger" disabled={locked()} onClick={() => setRemoving(m)}>
                            {working() === m.id ? 'Aguarde…' : 'Remover'}
                        </Button>
                    </article>
                )}
            </For>
            <Show when={removing()}>
                {(mod) => (
                    <Modal
                        title={`Remover ${mod().name}?`}
                        onClose={() => setRemoving(null)}
                        actions={
                            <>
                                <Button kind="outline" onClick={() => setRemoving(null)}>
                                    Cancelar
                                </Button>
                                <Button
                                    kind="danger"
                                    onClick={() => {
                                        // Read before closing: closing ends the <Show> that holds mod().
                                        const id = mod().id;
                                        setRemoving(null);
                                        act(id, 'mod_remove');
                                    }}
                                >
                                    Remover
                                </Button>
                            </>
                        }
                    >
                        <p>
                            Os arquivos deste mod saem da pasta de mods do {portName(props.port)}. O que ele substituiu
                            volta. O arquivo que você escolheu continua onde está.
                        </p>
                    </Modal>
                )}
            </Show>
        </>
    );
}
