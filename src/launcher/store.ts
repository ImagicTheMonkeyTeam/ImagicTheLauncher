import { createEffect, createResource, createRoot, createSignal } from 'solid-js';
import type {
    Boot,
    CatalogView,
    ExitView,
    GameCopy,
    Install,
    ManifestView,
    Page,
    PortView,
    Progress,
    Released,
    Resolution,
    RuntimeProgress,
    Section,
    Session,
    ShaderOutcome,
    ShaderProgress,
    StorageView
} from '@/launcher/types';
import { call, onEvent, open } from '@/lib/api';
import { decimal, duration } from '@/lib/format';
import { setLang, t } from '@/lib/i18n';

export interface Banner {
    id: string;
    tone: 'primary' | 'success' | 'danger' | 'neutral';
    text: string;
    action?: { label: string; run: () => void };
    progress?: () => Progress | null;
}

export const [boot, setBoot] = createSignal<Boot | null>(null);
export const [manifest, setManifest] = createSignal<ManifestView | null>(null);
export const [page, setPage] = createSignal<Page>({ name: 'ranking' });
export const [progress, setProgress] = createSignal<Record<string, Progress>>({});
export const [banners, setBanners] = createSignal<Banner[]>([]);
export const [whatsNew, setWhatsNew] = createSignal<Section[] | null>(null);
export const [unread, setUnread] = createSignal(0);
export const [playing, setPlaying] = createSignal<string | null>(null);
export const [launcherUpdate, setLauncherUpdate] = createSignal<string | null>(null);
export const [runtimeProgress, setRuntimeProgress] = createSignal<RuntimeProgress | null>(null);
export const [lastExit, setLastExit] = createSignal<ExitView | null>(null);
export const [wizardOpen, setWizardOpen] = createSignal(false);
/** A launch asked from outside the port's header found its files changed: the header asks what to do. */
export const [exeChanged, setExeChanged] = createSignal<{ id: string; text: string; noMods: boolean } | null>(null);
/** Bumped when something outside a block of the port page changes its mods or options. */
export const [portEdited, setPortEdited] = createSignal(0);
/** A shortcut asked for a port and it is not open yet: automatic updates wait. */
let opening = false;
/** Runtimes already in place during an "Instalar todos" (`<port>:<runtime>`, each port has its own
 * folder), shown as installed before the whole batch ends. */
export const [runtimeDone, setRuntimeDone] = createSignal<string[]>([]);
export const runtimeIsDone = (port: string, name: string) => runtimeDone().includes(`${port}:${name}`);
/** The last launcher update check failed (network, bad answer); told quietly in Settings. */
export const [updateCheckFailed, setUpdateCheckFailed] = createSignal(false);
export const [runtimeLog, setRuntimeLog] = createSignal<{ id: string; lines: string[] } | null>(null);
/** Port whose "Jogar" is pending (saves backup, checks): blocks a second click and any install meanwhile. */
export const [launching, setLaunching] = createSignal<string | null>(null);
/** The backend runs one action at a time (play, install, runtimes, launcher update): mirror it on the buttons. */
/** Port whose "Cancelar" was clicked: the button waits for the backend to stop the download. */
export const [cancelling, setCancelling] = createSignal<string | null>(null);
/** The launcher's own update download (`update-progress`), drawn under its banner. */
export const [launcherProgress, setLauncherProgress] = createSignal<Progress | null>(null);
/** "6M neste port" being put in or taken out. */
export const [sixmWork, setSixmWork] = createSignal<{ id: string; removing: boolean } | null>(null);
export const busy = () =>
    !!launching() || !!runtimeProgress() || !!sixmWork() || !!preparing() || Object.keys(progress()).length > 0;

/** The shader preparation under way, and how the last one of this run ended. */
export const [preparing, setPreparing] = createSignal<{
    id: string;
    since: number;
    progress: ShaderProgress | null;
    stopping: boolean;
} | null>(null);
export const [prepared, setPrepared] = createSignal<{ id: string; outcome: ShaderOutcome } | null>(null);

export async function prepareShaders(id: string) {
    if (busy() || playing()) return;
    setPrepared(null);
    setPreparing({ id, since: Date.now(), progress: null, stopping: false });
    const outcome = await call<ShaderOutcome>('shaders_prepare', { id }).catch(
        (error): ShaderOutcome => ({ kind: 'failed', message: String(error) })
    );
    setPreparing(null);
    setPrepared({ id, outcome });
}

export async function stopShaders() {
    setPreparing((p) => p && { ...p, stopping: true });
    await call('shaders_stop').catch((error) => pushBanner({ id: 'shaders', tone: 'danger', text: String(error) }));
}

const [catalogRequest, setCatalogRequest] = createSignal({ force: false });
export const [catalog] = createRoot(() =>
    createResource(catalogRequest, (request) => call<CatalogView>('catalog', { force: request.force }))
);
export const refetchCatalog = (force = false) => setCatalogRequest({ force });

const dismissed = new Set<string>();
// Only standing notices stay dismissed for the session; the result of an action always shows again.
const STANDING = /^(removed|no-game|launcher:|port:)/;

export function pushBanner(banner: Banner) {
    if (dismissed.has(banner.id)) return;
    setBanners((list) => [...list.filter((b) => b.id !== banner.id), banner]);
    // Confirmations go away on their own; errors and notices with an action wait for the person.
    if ((banner.tone === 'success' || banner.tone === 'neutral') && !banner.action)
        setTimeout(() => setBanners((list) => list.filter((b) => b !== banner)), 6000);
}

/** A notice whose problem is gone leaves on its own (not marked as dismissed by the person). */
export const clearBanner = (id: string) => setBanners((list) => list.filter((b) => b.id !== id));

// "Achamos 2 cópias…" goes once a folder is saved, whatever screen saved it; the crash notice of a
// port goes once its page (which explains the crash) is open.
createRoot(() =>
    createEffect(() => {
        if (boot()?.settings.gameDir) clearBanner('no-game');
        const here = page();
        if (here.name === 'port') clearBanner(`exit:${here.id}`);
    })
);

export function dismissBanner(id: string) {
    if (STANDING.test(id)) dismissed.add(id);
    setBanners((list) => list.filter((b) => b.id !== id));
}

/** Tag of an adopted port: the launcher cannot tell which release its files are. */
export const UNKNOWN_TAG = 'desconhecida';

/** A version as shown: the stored tag of an adopted port is a Portuguese word. */
export const shownTag = (tag: string) => (tag === UNKNOWN_TAG ? t('desconhecida') : tag);

export const PHASE = {
    baixando: /* t */ 'Baixando',
    conferindo: /* t */ 'Conferindo',
    instalando: /* t */ 'Instalando',
    copiando: /* t */ 'Copiando',
    removendo: /* t */ 'Desinstalando',
    pronto: /* t */ 'Pronto'
};

/** Ports whose update notes are open (only when the person asks). */
export const [notesOpen, setNotesOpen] = createSignal<string[] | null>(null);

export async function markNotesSeen(ids: string[]) {
    setNotesOpen(null);
    await call('notes_seen', { ids }).catch(() => null);
    await refreshBoot().catch(() => null);
}

const notesAction = (ids: string[]) => {
    const unread = ids.filter((id) => boot()?.settings.updateNotes[id]);
    return unread.length ? { label: t('O que mudou'), run: () => setNotesOpen(unread) } : undefined;
};

export async function adoptPort(id: string, path: string) {
    if (progress()[id]) return;
    setProgress((p) => ({ ...p, [id]: { id, phase: 'copiando', done: 0, total: null } }));
    try {
        await call('adopt_confirm', { id, path });
        pushBanner({
            id: `port-result:${id}`,
            tone: 'success',
            text: t('{name} adicionado. Já dá para jogar.', { name: portName(id) })
        });
        await refreshBoot().catch(() => null);
        refetchCatalog();
    } catch (error) {
        pushBanner({
            id: `port-result:${id}`,
            tone: 'danger',
            text: t('Erro ao adicionar {name}: {error}', { name: portName(id), error: String(error) })
        });
    } finally {
        endProgress(id);
    }
}

export const labOn = () => manifest()?.lab === true;

/** Ports installed in the game folder in use (the key is the folder as the backend stores it), without
 * the 6M client, which has the Servers page. */
export const installsHere = (): Record<string, Install> => {
    const settings = boot()?.settings;
    if (!settings?.gameDir) return {};
    const { fastermp: _, ...ports } = settings.installs[settings.gameDir.replace(/[\\/]+$/, '').toLowerCase()] ?? {};
    return ports;
};
export const LAB_SITE = 'https://portwatch-vi.xyz/';

export const portName = (id: string) =>
    manifest()?.ports.find((p) => p.id === id)?.name ?? (id === 'fastermp' ? '6M' : id);

export async function refreshBoot() {
    const next = await call<Boot>('boot');
    setLang(next.language);
    setBoot(next);
}

const endProgress = (id: string) =>
    setProgress((p) => {
        const next = { ...p };
        delete next[id];
        return next;
    });

/** `quiet`: no "instalado" banner (the automatic update sums every port up in one); errors still show. */
export async function installPort(id: string, tag: string | null = null, repair = false, quiet = false) {
    if (progress()[id]) return false;
    setProgress((p) => ({ ...p, [id]: { id, phase: 'baixando', done: 0, total: null } }));
    try {
        const install = await call<{ tag: string }>('port_install', { id, tag, repair });
        await refreshBoot().catch(() => null);
        refetchCatalog();
        if (!quiet)
            pushBanner({
                id: `port-result:${id}`,
                tone: 'success',
                text: repair
                    ? t('{name} {tag} reparado.', { name: portName(id), tag: install.tag })
                    : t('{name} {tag} instalado.', { name: portName(id), tag: install.tag }),
                action: repair ? undefined : notesAction([id])
            });
        return true;
    } catch (error) {
        // "Cancelar": the .part stays and the next try goes on from there, so it is no failure.
        const cancelled = cancelling() === id;
        pushBanner({
            id: `port-result:${id}`,
            tone: cancelled ? 'neutral' : 'danger',
            text: cancelled
                ? String(error)
                : t('Erro ao instalar {name}: {error}', { name: portName(id), error: String(error) })
        });
        return false;
    } finally {
        endProgress(id);
        if (cancelling() === id) setCancelling(null);
    }
}

export function cancelInstall(id: string) {
    if (cancelling()) return;
    setCancelling(id);
    call('install_cancel').catch(() => setCancelling(null));
}

export async function rollbackPort(id: string) {
    if (progress()[id]) return;
    setProgress((p) => ({ ...p, [id]: { id, phase: 'instalando', done: 0, total: null } }));
    try {
        const install = await call<{ tag: string }>('port_rollback', { id });
        pushBanner({
            id: `port-result:${id}`,
            tone: 'success',
            text: t('{name} voltou para a {tag}, sem baixar de novo. Fixado nela.', {
                name: portName(id),
                tag: shownTag(install.tag)
            })
        });
        await refreshBoot().catch(() => null);
    } catch (error) {
        pushBanner({
            id: `port-result:${id}`,
            tone: 'danger',
            text: t('Erro ao voltar {name}: {error}', { name: portName(id), error: String(error) })
        });
    } finally {
        endProgress(id);
    }
}

/** Deletes the port folder (the backend backs up saves kept inside it first). */
export async function uninstallPort(id: string) {
    if (progress()[id]) return;
    setProgress((p) => ({ ...p, [id]: { id, phase: 'removendo', done: 0, total: null } }));
    try {
        const done = await call<{ savesInside: boolean }>('port_uninstall', { id, dry: false });
        pushBanner({
            id: `port-result:${id}`,
            tone: 'success',
            text: done.savesInside
                ? t('{name} desinstalado. Os saves que ficavam na pasta dele estão no backup.', { name: portName(id) })
                : t('{name} desinstalado.', { name: portName(id) })
        });
        await refreshBoot().catch(() => null);
        refetchCatalog();
    } catch (error) {
        pushBanner({
            id: `port-result:${id}`,
            tone: 'danger',
            text: t('Erro ao desinstalar {name}: {error}', { name: portName(id), error: String(error) })
        });
    } finally {
        endProgress(id);
    }
}

export async function installRuntimes(id: string, name?: string) {
    if (runtimeProgress()) return;
    setRuntimeDone([]);
    setRuntimeProgress({ id, name: name ?? '', done: 0, total: null, line: null, finished: false });
    setRuntimeLog({ id, lines: [] });
    try {
        await call('runtimes_install', { id, name: name ?? null });
        pushBanner({
            id: `rt-result:${id}`,
            tone: 'success',
            text: t('Runtimes do {name} instalados.', { name: portName(id) })
        });
    } catch (error) {
        pushBanner({
            id: `rt-result:${id}`,
            tone: 'danger',
            text: t('Erro nos runtimes do {name}: {error}', { name: portName(id), error: String(error) })
        });
    } finally {
        setRuntimeProgress(null);
    }
}

/** Downloads the 6M program first when it is not here, then has it install into the port. */
export async function putSixm(id: string) {
    if (sixmWork()) return;
    setSixmWork({ id, removing: false });
    try {
        const client = await call<{ present: boolean }>('sixm_view');
        // Its own banner says why a download failed.
        if (!client.present && !(await installPort('fastermp', null, false, true))) return;
        const remark = await call<string | null>('sixm_port_install', { id });
        pushBanner({
            id: `sixm:${id}`,
            tone: remark ? 'neutral' : 'success',
            text: remark ?? t('6M instalado no {name}.', { name: portName(id) })
        });
    } catch (error) {
        pushBanner({
            id: `sixm:${id}`,
            tone: 'danger',
            text: t('6M no {name}: {error}', { name: portName(id), error: String(error) })
        });
    } finally {
        setSixmWork(null);
    }
}

export async function takeSixm(id: string) {
    if (sixmWork()) return;
    setSixmWork({ id, removing: true });
    try {
        await call('sixm_port_remove', { id });
        pushBanner({ id: `sixm:${id}`, tone: 'success', text: t('6M tirado do {name}.', { name: portName(id) }) });
    } catch (error) {
        pushBanner({
            id: `sixm:${id}`,
            tone: 'danger',
            text: t('6M no {name}: {error}', { name: portName(id), error: String(error) })
        });
    } finally {
        setSixmWork(null);
    }
}

/** Returns the warning when the port's exe changed since install (nothing was opened). */
export async function launchPort(id: string, force = false, noMods = false): Promise<string | null> {
    if (launching() || playing()) return null;
    setLaunching(id);
    try {
        const changed = await call<string | null>('port_launch', { id, force, noMods });
        if (changed) return changed;
        clearBanner(`launch:${id}`);
        setPlaying(id);
        await refreshBoot().catch(() => null);
    } catch (error) {
        pushBanner({ id: `launch:${id}`, tone: 'danger', text: String(error) });
    } finally {
        setLaunching(null);
    }
    return null;
}

export const copyText = (text: string, ok: string) =>
    navigator.clipboard
        .writeText(text)
        .then(() => pushBanner({ id: `copy:${ok}`, tone: 'success', text: ok }))
        .catch(() => pushBanner({ id: 'copy-err', tone: 'danger', text: t('Não foi possível copiar.') }));

export const storageInfo = () => call<StorageView | null>('storage_info').catch(() => null);

export async function updateLauncher() {
    // The portable copy is updated by hand: the installer would turn it into an installed one.
    const where = await storageInfo();
    if (where?.portable) return open(where.releases);
    pushBanner({
        id: 'launcher-auto',
        tone: 'primary',
        text: t('Atualizando o launcher para a v{version}…', { version: launcherUpdate() ?? '' }),
        progress: launcherProgress
    });
    try {
        await call('update_install');
    } catch (error) {
        dismissBanner('launcher-auto');
        pushBanner({
            id: 'launcher-err',
            tone: 'danger',
            text: t('Não foi possível atualizar o launcher: {error}', { error: String(error) })
        });
    } finally {
        setLauncherProgress(null);
    }
}

export async function stopPort() {
    await call('port_stop').catch((error) => pushBanner({ id: 'stop', tone: 'danger', text: String(error) }));
    await pollPlaying();
}

export const [packing, setPacking] = createSignal(false);

export async function packLogs() {
    if (packing()) return;
    setPacking(true);
    try {
        const path = await call<string>('logs_pack');
        pushBanner({
            id: 'pack',
            tone: 'success',
            text: t('Logs empacotados, sem seus dados pessoais: {path}', { path })
        });
    } catch (error) {
        pushBanner({
            id: 'pack',
            tone: 'danger',
            text: t('Não foi possível empacotar os logs: {error}', { error: String(error) })
        });
    } finally {
        setPacking(false);
    }
}

export const [sessionEnded, setSessionEnded] = createSignal(0);

export const sessionText = (s: Session) =>
    [
        t('{time} de jogo', { time: duration(s.seconds) }),
        s.fps ? t('FPS médio {fps}', { fps: decimal(s.fps.avg, 0) }) : null,
        s.crashed ? t('fechou com erro') : null,
        s.noMods ? t('sem mods') : null
    ]
        .filter(Boolean)
        .join(' · ');

/** Polls the session; when a port closes, sums it up once and explains a crash. */
async function pollPlaying() {
    const before = playing();
    const now = await call<string | null>('playing').catch(() => before);
    setPlaying(now);
    if (!before || now) return;
    setSessionEnded((n) => n + 1);
    const session = await call<(Session & { report: string | null }) | null>('session_last').catch(() => null);
    if (session) {
        const report = session.report;
        pushBanner({
            id: `session:${session.port}`,
            tone: 'neutral',
            text: `${portName(session.port)}: ${sessionText(session)}.`,
            action: report ? { label: t('Relatar no PortWatch'), run: () => open(report) } : undefined
        });
    }
    const exit = await call<ExitView | null>('port_exit').catch(() => null);
    if (!exit) return;
    setLastExit(exit);
    // The port's page already shows what to do: no banner pointing to it.
    const here = page();
    if (here.name === 'port' && here.id === exit.id) return;
    pushBanner({
        id: `exit:${exit.id}`,
        tone: 'danger',
        text: `${
            exit.code
                ? t('{name} fechou com erro ({code}).', { name: portName(exit.id), code: exit.code })
                : t('{name} fechou com erro.', { name: portName(exit.id) })
        } ${exit.advice?.problem ?? ''}`,
        action: {
            label: t('O que fazer'),
            run: () => {
                clearBanner(`exit:${exit.id}`);
                setPage({ name: 'port', id: exit.id });
            }
        }
    });
}

const updatable = (view: PortView): Extract<Resolution, { kind: 'ready' }> | null => {
    const r = view.resolution;
    // An adopted port is only updated when the person asks.
    if (r.kind !== 'ready' || r.test || view.pinned || !view.installedPresent || view.install?.tag === r.tag)
        return null;
    if (view.install?.tag === UNKNOWN_TAG) return null;
    return r;
};

export const autoUpdate = () => boot()?.settings.autoUpdate ?? true;
export const following = () => boot()?.settings.following ?? [];

export async function toggleFollow(id: string) {
    await call('set_follow', { id, on: !following().includes(id) }).catch((error) =>
        pushBanner({
            id: 'follow-err',
            tone: 'danger',
            text: t('Não foi possível salvar: {error}', { error: String(error) })
        })
    );
    await refreshBoot().catch(() => null);
}

let checking = false;

/** Ports instalados com versão nova para pegar; nenhum com port aberto ou outra ação em andamento. */
async function updatesHere() {
    const found: { id: string; tag: string }[] = [];
    for (const id of Object.keys(installsHere())) {
        if (playing() || busy()) return [];
        const view = await call<PortView>('port_view', { id }).catch(() => null);
        const ready = view && updatable(view);
        if (ready) found.push({ id, tag: ready.tag });
    }
    return found;
}

/** Every port of `updatesHere`, one at a time: updated by itself (the setting is on) or a notice with
 * "Atualizar". Pinned, test, missing and blocked ports are left alone. */
async function checkInstalled(updates: { id: string; tag: string }[]) {
    const done: string[] = [];
    const changed: string[] = [];
    for (const { id, tag } of updates) {
        if (opening) break;
        if (!autoUpdate()) {
            pushBanner({
                id: `port:${id}:${tag}`,
                tone: 'primary',
                text: t('{name} {tag} disponível.', { name: portName(id), tag }),
                action: {
                    label: t('Atualizar'),
                    run: () => {
                        setPage({ name: 'port', id });
                        installPort(id);
                    }
                }
            });
            continue;
        }
        if (playing() || busy()) break;
        pushBanner({
            id: `auto:${id}`,
            tone: 'primary',
            text: t('Atualizando {name} para {tag}…', { name: portName(id), tag })
        });
        if (await installPort(id, null, false, true)) {
            done.push(`${portName(id)} ${tag}`);
            changed.push(id);
        }
        dismissBanner(`auto:${id}`);
    }
    if (done.length)
        pushBanner({
            id: 'auto-summary',
            tone: 'success',
            text: t('Atualizado sozinho: {list}. Saves e configurações mantidos.', { list: done.join(', ') }),
            action: notesAction(changed)
        });
}

/** A followed port got a new version: a banner here (and a Windows notice from the backend when the
 * launcher is behind other windows). */
function announceFollowed(released: Released[]) {
    for (const r of released)
        pushBanner({
            id: `follow:${r.id}:${r.tag}`,
            tone: 'primary',
            text: t('{name} {tag} saiu.', { name: r.name, tag: r.tag }),
            action: {
                label: t('Ver'),
                run: () => {
                    clearBanner(`follow:${r.id}:${r.tag}`);
                    setPage({ name: 'port', id: r.id });
                }
            }
        });
}

/** Port seguido e instalado com a atualização na fila tem um aviso só: o da atualização, nunca o "saiu" junto. */
async function refreshPorts() {
    const released = await call<Released[]>('follow_check').catch(() => [] as Released[]);
    if (checking) return announceFollowed(released);
    checking = true;
    try {
        const updates = await updatesHere();
        announceFollowed(released.filter((r) => !updates.some((u) => u.id === r.id)));
        await checkInstalled(updates);
    } finally {
        checking = false;
    }
}

/** `--play` from a shortcut: the port page, then the same launch as "Jogar". */
async function playFromShortcut() {
    opening = true;
    try {
        const id = await call<string | null>('play_take');
        if (id) await openAndPlay(id);
    } catch (error) {
        pushBanner({ id: 'shortcut', tone: 'danger', text: String(error) });
    } finally {
        opening = false;
    }
}

/** The port's page with the port opening: what stops it, if anything, shows right there. */
export async function openAndPlay(id: string) {
    setPage({ name: 'port', id });
    await refreshBoot().catch(() => null);
    if (playing() || launching()) {
        const text = t('{name} já está aberto ou abrindo.', { name: portName(playing() ?? launching() ?? id) });
        pushBanner({ id: `launch:${id}`, tone: 'neutral', text });
        return;
    }
    const changed = await launchPort(id);
    if (changed) setExeChanged({ id, text: changed, noMods: false });
}

async function checkLauncher(auto: boolean) {
    const version = await call<string | null>('update_check')
        .then((v) => {
            setUpdateCheckFailed(false);
            return v;
        })
        .catch(() => {
            setUpdateCheckFailed(true);
            return null;
        });
    setLauncherUpdate(version);
    if (!version) return false;
    const where = await storageInfo();
    if (where?.portable) {
        pushBanner({
            id: `launcher:${version}`,
            tone: 'primary',
            text: t(
                'Launcher v{version} disponível. A versão portátil não se atualiza sozinha: baixe na página do launcher.',
                { version }
            ),
            action: { label: t('Abrir página'), run: () => open(where.releases) }
        });
        return false;
    }
    if (auto) {
        pushBanner({
            id: 'launcher-auto',
            tone: 'primary',
            text: t('Atualizando o launcher para a v{version}…', { version }),
            progress: launcherProgress
        });
        return call('update_install')
            .then(() => true)
            .catch(() => {
                dismissBanner('launcher-auto');
                return false;
            })
            .finally(() => setLauncherProgress(null));
    }
    pushBanner({
        id: `launcher:${version}`,
        tone: 'primary',
        text: t('Launcher v{version} disponível.', { version }),
        action: { label: t('Atualizar'), run: updateLauncher }
    });
    return false;
}

async function refreshNews() {
    const view = await call<{ news: { items: { id: string }[] }; read: string[] }>('news_load', { force: false }).catch(
        () => null
    );
    if (view) setUnread(view.news.items.filter((i) => !view.read.includes(i.id)).length);
}

export async function start() {
    onEvent<Progress>('install-progress', (p) => {
        if (progress()[p.id]) setProgress((all) => ({ ...all, [p.id]: p }));
    });
    onEvent<Progress>('update-progress', setLauncherProgress);
    onEvent<{ id: string; progress: ShaderProgress | null }>('shader-progress', (tick) => {
        setPreparing((p) => (p && p.id === tick.id ? { ...p, progress: tick.progress } : p));
    });
    onEvent<RuntimeProgress>('runtime-progress', (p) => {
        if (runtimeProgress()?.id !== p.id) return;
        if (p.finished) {
            setRuntimeDone((done) => [...done, `${p.id}:${p.name}`]);
            return;
        }
        setRuntimeProgress(p);
        const line = p.line;
        if (line)
            setRuntimeLog((log) => (log?.id === p.id ? { id: p.id, lines: [...log.lines, line].slice(-50) } : log));
    });
    // The launcher update is checked beside the boot, never in front of it (a hung network must not
    // keep the window empty); the port's own auto-update waits for it so both never race.
    // Opened by a shortcut: the game goes first, so the launcher only announces its own new version.
    onEvent<null>('play-request', () => playFromShortcut());
    onEvent<null>('other-copy', () =>
        pushBanner({
            id: 'other-copy',
            tone: 'neutral',
            text: t('Você abriu outra cópia do launcher. Esta já estava aberta: feche para usar a outra.')
        })
    );
    const pending = call<boolean>('play_pending').catch(() => false);
    const launcherCheck = pending.then((shortcut) => checkLauncher(!shortcut));
    storageInfo().then((where) => {
        if (where?.warning) pushBanner({ id: 'portable', tone: 'danger', text: where.warning });
    });
    let first: Boot;
    try {
        first = await call<Boot>('boot');
    } catch (error) {
        pushBanner({
            id: 'boot-err',
            tone: 'danger',
            text: t('Não foi possível iniciar: {error}', { error: String(error) }),
            action: { label: t('Tentar de novo'), run: () => location.reload() }
        });
        return;
    }
    setLang(first.language);
    setBoot(first);
    setPlaying(first.playing);
    const installed = Object.values(first.settings.installs).some((ports) => Object.keys(ports).length);
    if (!first.settings.wizardDone && !installed) setWizardOpen(true);
    const shortcut = await pending;
    if (first.whatsNew.length) {
        if (!shortcut) setWhatsNew(first.whatsNew);
    } else if (first.settings.lastSeenVersion !== first.version) call('mark_seen').catch(() => null);
    const view = await call<ManifestView>('manifest_load', { force: false }).catch(() => null);
    setManifest(view);
    if (view?.removedNotice) pushBanner({ id: 'removed', tone: 'danger', text: view.removedNotice });
    if (!first.settings.gameDir)
        call<GameCopy[]>('game_detect')
            .catch(() => [] as GameCopy[])
            .then((copies) => {
                if (copies.length === 1) refreshBoot().catch(() => null);
                else
                    pushBanner({
                        id: 'no-game',
                        tone: 'neutral',
                        text: copies.length
                            ? t('Achamos {n} cópias do jogo. Escolha qual usar.', { n: copies.length })
                            : t('Não achamos a pasta do jogo.'),
                        action: { label: t('Escolher'), run: () => setPage({ name: 'settings' }) }
                    });
            });
    refreshNews();
    // A shortcut's port is not updated on this pass, even if it could not open: the reason stays on
    // screen as it was. The periodic check takes care of the rest.
    if (shortcut) await playFromShortcut();
    else
        launcherCheck.then((updating) => {
            if (!updating) refreshPorts();
        });
    let last = Date.now();
    const periodic = () => {
        last = Date.now();
        pollPlaying();
        refreshPorts();
        checkLauncher(false);
    };
    setInterval(periodic, 15 * 60 * 1000);
    setInterval(pollPlaying, 5000);
    window.addEventListener('focus', () => Date.now() - last > 5 * 60 * 1000 && periodic());
}
