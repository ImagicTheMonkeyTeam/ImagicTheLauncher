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
    storageInfo,
    updateCheckFailed
} from '@/launcher/store';
import type { GameCopy, Issue, Vendor } from '@/launcher/types';
import { call, inTauri, pickFolder, reason } from '@/lib/api';
import { decimal } from '@/lib/format';
import { t } from '@/lib/i18n';

type Choice = 'auto' | 'nvidia' | 'amd';

/** A setting that failed says so; the control shows the saved value again. */
const save = (run: () => Promise<unknown>) =>
    run()
        .catch((error) =>
            pushBanner({
                id: 'settings-err',
                tone: 'danger',
                text: t('Não foi possível salvar: {error}', { error: reason(error) })
            })
        )
        .finally(() => refreshBoot().catch(() => null));

export function SettingsPage() {
    const [issues, { refetch }] = createResource(
        () => boot()?.settings.gameDir,
        () => call<Issue[]>('game_check').catch(() => [] as Issue[])
    );
    const [storage] = createResource(storageInfo);
    const openData = () =>
        call('data_open').catch((error) => pushBanner({ id: 'data-open', tone: 'danger', text: reason(error) }));
    const vendorChoice = (): Choice => (boot()?.settings.vendor as Choice | null) ?? 'auto';

    const setVendor = (value: Choice) =>
        save(async () => {
            await call<Vendor>('set_vendor', { vendor: value === 'auto' ? null : value });
            refetchCatalog();
        });

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader
                icon={settings}
                title={t('Configurações')}
                subtitle={t('Pasta do jogo, placa de vídeo e launcher')}
            />
            <div class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-2 pt-2 pb-6">
                <GameFolder onChange={refetch} />
                <Show when={boot()?.settings.gameDir}>
                    <div class="flex flex-col gap-1.5">
                        <Show
                            when={(issues() ?? []).length}
                            fallback={
                                <div class="flex h-12 items-center gap-3 rounded-field px-4 text-sm panel">
                                    <Glyph svg={check} class="size-4 text-ok" />
                                    {t('Pasta do jogo completa.')}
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
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-2 panel">
                    <span class="text-sm text-soft">{t('Idioma')}</span>
                    <Segmented
                        items={[
                            { value: 'auto', label: t('O do Windows') },
                            { value: 'pt', label: 'Português' },
                            { value: 'en', label: 'English' },
                            { value: 'es', label: 'Español' }
                        ]}
                        active={boot()?.settings.language ?? 'auto'}
                        onSelect={(value) =>
                            save(async () => {
                                await call('set_language', { language: value === 'auto' ? null : value });
                                refetchCatalog();
                            })
                        }
                    />
                </div>
                <SectionTitle>{t('Placa de vídeo')}</SectionTitle>
                <FactList
                    items={[
                        { label: t('Placa'), value: boot()?.system.gpu ?? t('Não detectada') },
                        { label: t('Memória de vídeo'), value: `${decimal(boot()?.system.vramGb)} GB` },
                        { label: t('Memória RAM'), value: `${decimal(boot()?.system.ramGb)} GB` }
                    ]}
                />
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-2 panel">
                    <span class="text-sm text-soft">{t('Pacote dos ports')}</span>
                    <Segmented
                        items={[
                            { value: 'auto', label: t('Automático') },
                            { value: 'nvidia', label: 'NVIDIA' },
                            { value: 'amd', label: 'AMD' }
                        ]}
                        active={vendorChoice()}
                        onSelect={setVendor}
                    />
                </div>
                <PcCheck />
                <SectionTitle>{t('Ports')}</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <label for="auto-update" class="flex flex-col gap-1">
                        <span class="text-sm text-ink">{t('Atualizar os ports instalados sozinho')}</span>
                        <span class="text-xs text-soft">
                            {t(
                                'Quando o launcher abre e a cada 15 minutos, um port por vez. Saves e configurações ficam. Port fixado numa versão e port aberto ficam como estão. Desligado, só avisa.'
                            )}
                        </span>
                    </label>
                    <Toggle
                        id="auto-update"
                        label={t('Atualizar os ports instalados sozinho')}
                        checked={autoUpdate()}
                        onChange={(on) => save(() => call('set_auto_update', { on }))}
                    />
                </div>
                <SectionTitle>{t('Controle')}</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <label for="gamepad" class="flex flex-col gap-1">
                        <span class="text-sm text-ink">{t('Usar o launcher com controle')}</span>
                        <span class="text-xs text-soft">
                            {t(
                                'Direcional ou analógico movem, A aciona, B volta, LB e RB trocam de página, Y vai para a busca e os gatilhos rolam. Com um port aberto, o controle fica só no jogo.'
                            )}
                        </span>
                    </label>
                    <Toggle
                        id="gamepad"
                        label={t('Usar o launcher com controle')}
                        checked={boot()?.settings.gamepad ?? true}
                        onChange={(on) => save(() => call('set_gamepad', { on }))}
                    />
                </div>
                <SectionTitle>Discord</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <label for="discord" class="flex flex-col gap-1">
                        <span class="text-sm text-ink">
                            {t('Mostrar no Discord que você está no launcher e o port aberto')}
                        </span>
                        <span class="text-xs text-soft">
                            {boot()?.discordReady
                                ? t(
                                      'Só "No ImagicTheLauncher", o nome do port e o tempo de jogo, pelo Discord aberto neste PC.'
                                  )
                                : t('Ainda indisponível nesta versão do launcher.')}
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
                <SectionTitle>{t('Backups de saves')}</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-2 panel">
                    <span class="text-sm text-soft">{t('Guardar por port, no máximo')}</span>
                    <Segmented
                        items={[3, 5, 10, 20].map((n) => ({ value: String(n), label: t('{n} backups', { n }) }))}
                        active={String(boot()?.settings.backupKeep ?? 10)}
                        onSelect={(value) => save(() => call('set_backup_keep', { keep: Number(value) }))}
                    />
                </div>
                <DiskSpace />
                <SectionTitle>{t('Dados do launcher')}</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <span class="flex min-w-0 flex-col gap-1">
                        <span class="text-sm text-ink">
                            {storage()?.portable ? t('Modo portátil') : t('Modo normal')}
                        </span>
                        <span class="text-xs text-soft">
                            {storage()?.portable
                                ? t(
                                      'Preferências, backups, logs, cache e downloads ficam nesta pasta, ao lado do programa.'
                                  )
                                : t(
                                      'Preferências, backups, logs e cache ficam nesta pasta. Os downloads ficam na pasta temporária do Windows.'
                                  )}
                        </span>
                        <span class="text-xs break-all text-second">{storage()?.dir ?? '—'}</span>
                        <Show when={storage()?.warning}>{(w) => <span class="text-xs text-bad">{w()}</span>}</Show>
                    </span>
                    <Button kind="outline" onClick={openData}>
                        {t('Abrir pasta')}
                    </Button>
                </div>
                <SectionTitle>{t('Suporte')}</SectionTitle>
                <div class="flex items-center justify-between gap-4 rounded-field px-4 py-3 panel">
                    <span class="flex flex-col gap-1">
                        <span class="text-sm text-ink">{t('Empacotar logs para pedir ajuda')}</span>
                        <span class="text-xs text-soft">
                            {t(
                                'Um .zip com os logs do launcher e dos ports e um resumo do PC. Sem seu nome de usuário, sem o nome do PC e sem senhas ou tokens; a pasta pessoal vira %USERPROFILE%.'
                            )}
                        </span>
                    </span>
                    <Button kind="outline" disabled={packing()} onClick={packLogs}>
                        {packing() ? t('Empacotando…') : t('Empacotar logs')}
                    </Button>
                </div>
                <SectionTitle
                    actions={
                        <Button kind="outline" onClick={() => setWizardOpen(true)}>
                            {t('Abrir assistente')}
                        </Button>
                    }
                >
                    Launcher
                </SectionTitle>
                <FactList
                    items={[
                        { label: t('Versão'), value: `v${boot()?.version ?? '—'}` },
                        {
                            label: t('Lista de ports'),
                            value: { remoto: t('Atualizada'), cache: t('Guardada'), embutido: t('Embutida') }[
                                manifest()?.source ?? 'embutido'
                            ]
                        },
                        {
                            label: t('Atualização automática'),
                            value: !boot()?.publicRepo
                                ? t('Canal não configurado')
                                : storage()?.portable
                                  ? t('Só avisa (versão portátil)')
                                  : updateCheckFailed()
                                    ? t('Ligada · não foi possível checar agora')
                                    : t('Ligada')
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
            setNote(found.length ? null : t('Não achamos a pasta do jogo. Escolha manualmente.'));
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
                            {searching() ? t('Procurando…') : t('Detectar')}
                        </Button>
                        <Button kind="outline" disabled={!inTauri} onClick={choose}>
                            {t('Escolher pasta')}
                        </Button>
                    </div>
                }
            >
                {t('Pasta do jogo')}
            </SectionTitle>
            <FactList
                items={[
                    { label: t('Pasta'), value: boot()?.settings.gameDir ?? t('Não escolhida') },
                    { label: t('Versão do jogo'), value: boot()?.game?.version ?? '—' }
                ]}
            />
            <Show when={note()}>{(n) => <Note>{n()}</Note>}</Show>
            <Show when={copies().length === 1 && copies()[0].dir === boot()?.settings.gameDir}>
                <Note>{t('Achamos só esta cópia do jogo, e é a que já está em uso.')}</Note>
            </Show>
            <Show when={copies().length > 1 || (copies().length === 1 && copies()[0].dir !== boot()?.settings.gameDir)}>
                <div class="flex flex-col gap-1.5">
                    <span class="text-sm text-soft">
                        {copies().length > 1
                            ? t('Achamos {n} cópias do jogo (pelo MicrosoftGame.config). Escolha qual usar.', {
                                  n: copies().length
                              })
                            : t('Achamos esta cópia do jogo (pelo MicrosoftGame.config), diferente da pasta em uso.')}
                    </span>
                    <For each={copies()}>
                        {(copy) => (
                            <div class="flex h-12 shrink-0 items-center gap-3 rounded-field px-4 text-sm panel">
                                <span class="min-w-0 flex-1 truncate">{copy.dir}</span>
                                <span class="text-xs text-soft tabular-nums">
                                    {copy.version
                                        ? t('versão {version}', { version: copy.version })
                                        : t('versão desconhecida')}
                                </span>
                                <Show
                                    when={copy.dir !== boot()?.settings.gameDir}
                                    fallback={<Glyph svg={check} class="size-4 text-ok" />}
                                >
                                    <Button kind="outline" onClick={() => use(copy.dir)}>
                                        {t('Usar esta')}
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
