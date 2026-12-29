import { createResource, createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { FactList } from '@/components/FactList';
import { Glyph } from '@/components/Glyph';
import { Note } from '@/components/Note';
import { PageHeader } from '@/components/PageHeader';
import { SectionTitle } from '@/components/SectionTitle';
import { Segmented } from '@/components/Segmented';
import { Toggle } from '@/components/Toggle';
import check from '@/icons/checkmark-circle-02.svg?raw';
import alert from '@/icons/circle-alert.svg?raw';
import settings from '@/icons/settings.svg?raw';
import { DiskSpace } from '@/launcher/pages/DiskSpace';
import { PcCheck } from '@/launcher/pages/PcCheck';
import {
    autoUpdate,
    boot,
    manifest,
    packing,
    packLogs,
    pushBanner,
    refetchCatalog,
    refreshBoot,
    setWizardOpen,
    updateCheckFailed
} from '@/launcher/store';
import type { GameCopy, Issue, Vendor } from '@/launcher/types';
import { call, inTauri, pickFolder, reason } from '@/lib/api';
import { decimal } from '@/lib/format';

type Choice = 'auto' | 'nvidia' | 'amd';

/** A setting that failed says so; the control shows the saved value again. */
const save = (run: () => Promise<unknown>) =>
    run()
        .catch((error) =>
            pushBanner({ id: 'settings-err', tone: 'danger', text: `Não foi possível salvar: ${reason(error)}` })
        )
        .finally(() => refreshBoot().catch(() => null));

export function SettingsPage() {
    const [issues, { refetch }] = createResource(
        () => boot()?.settings.gameDir,
        () => call<Issue[]>('game_check').catch(() => [] as Issue[])
    );
    const vendorChoice = (): Choice => (boot()?.settings.vendor as Choice | null) ?? 'auto';

    const setVendor = (value: Choice) =>
        save(async () => {
            await call<Vendor>('set_vendor', { vendor: value === 'auto' ? null : value });
            refetchCatalog();
        });

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader icon={settings} title="Configurações" subtitle="Pasta do jogo, placa de vídeo e launcher" />
            <div class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-2 pt-2 pb-6">
                <GameFolder onChange={refetch} />
                <Show when={boot()?.settings.gameDir}>
                    <div class="flex flex-col gap-1.5">
                        <Show
                            when={(issues() ?? []).length}
                            fallback={
                                <div class="flex h-12 items-center gap-3 rounded-field px-4 text-sm panel">
                                    <Glyph svg={check} class="size-4 text-ok" />
                                    Pasta do jogo completa.
                                </div>
                            }
                        >
                            <For each={issues()}>
                                {(issue) => (
                                    <div class="flex items-start gap-3 rounded-field px-4 py-3 text-sm panel">
                                        <Glyph
                                            svg={alert}
                                            class={`size-4 shrink-0 ${issue.blocking ? 'text-bad' : 'text-soft'}`}
                                        />
                                        {issue.text}
                                    </div>
                                )}
                            </For>
                        </Show>
                    </div>
                </Show>
                <SectionTitle>Placa de vídeo</SectionTitle>
                <FactList
                    items={[
                        { label: 'Placa', value: boot()?.system.gpu ?? 'Não detectada' },
                        { label: 'Memória de vídeo', value: `${decimal(boot()?.system.vramGb)} GB` },
                        { label: 'Memória RAM', value: `${decimal(boot()?.system.ramGb)} GB` }
                    ]}
                />
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-2 panel">
                    <span class="text-sm text-soft">Pacote dos ports</span>
                    <Segmented
                        items={[
                            { value: 'auto', label: 'Automático' },
                            { value: 'nvidia', label: 'NVIDIA' },
                            { value: 'amd', label: 'AMD' }
                        ]}
                        active={vendorChoice()}
                        onSelect={setVendor}
                    />
                </div>
                <PcCheck />
                <SectionTitle>Ports</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <label for="auto-update" class="flex flex-col gap-1">
                        <span class="text-sm text-ink">Atualizar os ports instalados sozinho</span>
                        <span class="text-xs text-soft">
                            Quando o launcher abre e a cada 15 minutos, um port por vez. Saves e configurações ficam.
                            Port fixado numa versão e port aberto ficam como estão. Desligado, só avisa.
                        </span>
                    </label>
                    <Toggle
                        id="auto-update"
                        label="Atualizar os ports instalados sozinho"
                        checked={autoUpdate()}
                        onChange={(on) => save(() => call('set_auto_update', { on }))}
                    />
                </div>
                <SectionTitle>Discord</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <label for="discord" class="flex flex-col gap-1">
                        <span class="text-sm text-ink">
                            Mostrar no Discord que você está no launcher e o port aberto
                        </span>
                        <span class="text-xs text-soft">
                            {boot()?.discordReady
                                ? 'Só "No ImagicTheLauncher", o nome do port e o tempo de jogo, pelo Discord aberto neste PC.'
                                : 'Ainda indisponível nesta versão do launcher.'}
                        </span>
                    </label>
                    <Toggle
                        id="discord"
                        label="Discord Rich Presence"
                        checked={boot()?.settings.discord ?? true}
                        disabled={!boot()?.discordReady}
                        onChange={(on) => save(() => call('set_discord', { on }))}
                    />
                </div>
                <SectionTitle>Backups de saves</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-2 panel">
                    <span class="text-sm text-soft">Guardar por port, no máximo</span>
                    <Segmented
                        items={[3, 5, 10, 20].map((n) => ({ value: String(n), label: `${n} backups` }))}
                        active={String(boot()?.settings.backupKeep ?? 10)}
                        onSelect={(value) => save(() => call('set_backup_keep', { keep: Number(value) }))}
                    />
                </div>
                <DiskSpace />
                <SectionTitle>Suporte</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <span class="flex flex-col gap-1">
                        <span class="text-sm text-ink">Empacotar logs para pedir ajuda</span>
                        <span class="text-xs text-soft">
                            Um .zip com os logs do launcher e dos ports e um resumo do PC. Sem seu nome de usuário, sem
                            o nome do PC e sem senhas ou tokens; a pasta pessoal vira %USERPROFILE%.
                        </span>
                    </span>
                    <Button kind="outline" disabled={packing()} onClick={packLogs}>
                        {packing() ? 'Empacotando…' : 'Empacotar logs'}
                    </Button>
                </div>
                <SectionTitle
                    actions={
                        <Button kind="outline" onClick={() => setWizardOpen(true)}>
                            Abrir assistente
                        </Button>
                    }
                >
                    Launcher
                </SectionTitle>
                <FactList
                    items={[
                        { label: 'Versão', value: `v${boot()?.version ?? '—'}` },
                        {
                            label: 'Lista de ports',
                            value: { remoto: 'Atualizada', cache: 'Guardada', embutido: 'Embutida' }[
                                manifest()?.source ?? 'embutido'
                            ]
                        },
                        {
                            label: 'Atualização automática',
                            value: !boot()?.publicRepo
                                ? 'Canal não configurado'
                                : updateCheckFailed()
                                  ? 'Ligada · não foi possível checar agora'
                                  : 'Ligada'
                        }
                    ]}
                />
            </div>
        </section>
    );
}

/** Game folder: detect every copy (MicrosoftGame.config), pick one or choose by hand. */
export function GameFolder(props: { onChange?: () => void }) {
    const [note, setNote] = createSignal<string | null>(null);
    const [searching, setSearching] = createSignal(false);
    const [copies, setCopies] = createSignal<GameCopy[]>([]);
    // Errors go to the note under the folder, where the person is looking.
    const attempt = (run: () => Promise<unknown>) =>
        run()
            .catch((error) => setNote(reason(error)))
            .then(async () => {
                await refreshBoot().catch(() => null);
                props.onChange?.();
            });

    const choose = () =>
        attempt(async () => {
            const path = await pickFolder();
            if (!path) return;
            const result = await call<{ dir: string | null; message: string | null }>('game_choose', { path });
            setNote(result.message);
        });

    const detect = () =>
        attempt(async () => {
            setSearching(true);
            const found = await call<GameCopy[]>('game_detect').finally(() => setSearching(false));
            setCopies(found);
            setNote(found.length ? null : 'Não achamos a pasta do jogo. Escolha manualmente.');
        });

    const use = (dir: string) =>
        attempt(async () => {
            await call('game_choose', { path: dir });
            setNote(null);
        });

    return (
        <>
            <SectionTitle
                actions={
                    <div class="flex gap-2">
                        <Button kind="outline" disabled={searching()} onClick={detect}>
                            {searching() ? 'Procurando…' : 'Detectar'}
                        </Button>
                        <Button kind="outline" disabled={!inTauri} onClick={choose}>
                            Escolher pasta
                        </Button>
                    </div>
                }
            >
                Pasta do jogo
            </SectionTitle>
            <FactList
                items={[
                    { label: 'Pasta', value: boot()?.settings.gameDir ?? 'Não escolhida' },
                    { label: 'Versão do jogo', value: boot()?.game?.version ?? '—' }
                ]}
            />
            <Show when={note()}>{(n) => <Note>{n()}</Note>}</Show>
            <Show when={copies().length === 1 && copies()[0].dir === boot()?.settings.gameDir}>
                <Note>Achamos só esta cópia do jogo, e é a que já está em uso.</Note>
            </Show>
            <Show when={copies().length > 1 || (copies().length === 1 && copies()[0].dir !== boot()?.settings.gameDir)}>
                <div class="flex flex-col gap-1.5">
                    <span class="text-sm text-soft">
                        {copies().length > 1
                            ? `Achamos ${copies().length} cópias do jogo (pelo MicrosoftGame.config). Escolha qual usar.`
                            : 'Achamos esta cópia do jogo (pelo MicrosoftGame.config), diferente da pasta em uso.'}
                    </span>
                    <For each={copies()}>
                        {(copy) => (
                            <div class="flex h-12 shrink-0 items-center gap-3 rounded-field px-4 text-sm panel">
                                <span class="min-w-0 flex-1 truncate">{copy.dir}</span>
                                <span class="text-xs text-soft tabular-nums">
                                    {copy.version ? `versão ${copy.version}` : 'versão desconhecida'}
                                </span>
                                <Show
                                    when={copy.dir !== boot()?.settings.gameDir}
                                    fallback={<Glyph svg={check} class="size-4 text-ok" />}
                                >
                                    <Button kind="outline" onClick={() => use(copy.dir)}>
                                        Usar esta
                                    </Button>
                                </Show>
                            </div>
                        )}
                    </For>
                </div>
            </Show>
        </>
    );
}
