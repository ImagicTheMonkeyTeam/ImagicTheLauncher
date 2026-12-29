import type { Lang } from '@/lib/i18n';

export type Vendor = 'nvidia' | 'amd' | 'intel' | 'unknown';

export interface VendorStat {
    reports: number;
    fps: number | null;
}

export interface Row {
    id: string;
    name: string;
    repo: string | null;
    retired: boolean;
    score: number | null;
    playable: boolean;
    fps: number | null;
    nvidia: VendorStat | null;
    amd: VendorStat | null;
    intel: VendorStat | null;
    works: number | null;
    crashesPerHour: number | null;
    vramGb: number | null;
    ramGb: number | null;
    testers: number;
    held: boolean;
    burst: boolean;
    need: { perf: number; cards: number; render: number; memory: number } | null;
    fpsRange: [number, number] | null;
    features: Record<string, number>;
    withEvidence: number;
    fpsMine: number | null;
    fits: boolean;
    /** Why it is out of "Para o meu PC", or why it only just fits. */
    fitNote: string | null;
    installable: boolean;
    down: boolean;
    installed: string | null;
}

export interface CatalogView {
    updated: string;
    testers: number;
    reports: number;
    saved: number;
    stale: boolean;
    rows: Row[];
}

export interface Install {
    tag: string;
    exe: string;
    asset: string;
    size: number;
    sha256: string | null;
    variant: string;
    previous: string | null;
    installedAt: number;
    exeSha256: string | null;
}

export interface Settings {
    gameDir: string | null;
    vendor: Vendor | null;
    selected: string | null;
    installs: Record<string, Record<string, Install>>;
    pinned: Record<string, string>;
    lastSeenVersion: string | null;
    readNews: string[];
    discord: boolean | null;
    language: Lang | null;
    backupKeep: number | null;
    wizardDone: boolean;
    options: Record<string, Record<string, string>>;
    autoUpdate: boolean | null;
    gamepad: boolean | null;
    following: string[];
    seenTags: Record<string, string>;
    updateNotes: Record<string, { tag: string; notes: string }>;
}

export interface SaveSource {
    id: string;
    names: string[];
    dir: string;
    newest: number;
    size: number;
    sameFormat: boolean;
}

export interface SaveSources {
    dir: string | null;
    hasSaves: boolean;
    sources: SaveSource[];
}

export interface FoundPort {
    path: string;
    dest: string;
    inPlace: boolean;
    exe: string;
    size: number;
    files: number;
}

export interface DiskUsage {
    ports: { id: string; name: string; current: number; previous: number }[];
    backups: number;
    downloads: number;
    disks: { name: string; free: number }[];
}

export interface System {
    gpu: string | null;
    vendor: Vendor | null;
    vramGb: number | null;
    ramGb: number | null;
    cpu: string | null;
}

export interface Change {
    tag: string | null;
    text: string;
}

export interface Section {
    version: string;
    date: string;
    items: Change[];
}

export interface StorageView {
    portable: boolean;
    dir: string;
    warning: string | null;
    releases: string;
}

export interface Boot {
    version: string;
    settings: Settings;
    system: System;
    vendor: Vendor;
    publicRepo: boolean;
    whatsNew: Section[];
    playing: string | null;
    discordReady: boolean;
    game: GameCopy | null;
    language: Lang;
}

export interface GameCopy {
    dir: string;
    title: string | null;
    version: string | null;
}

export interface Port {
    id: string;
    name: string;
    repo: string;
    tagPrefix: string;
    stableOnly: boolean;
    variants: Record<string, { asset: string; required: boolean }>;
    exe: string[];
    subdir: string;
    note: string;
    runtimes: string[];
    modsDir: string | null;
    sixm?: 'works' | 'fails';
    sixmNote?: string;
}

export interface ManifestView {
    source: 'remoto' | 'cache' | 'embutido';
    ports: Port[];
    removedNotice: string | null;
    lab: boolean;
}

export interface Picked {
    tag: string;
    title: string;
    notes: string | null;
    published: string | null;
    test: boolean;
    stale: boolean;
    variant: string;
    asset: { name: string; url: string; size: number | null; sha256: string | null };
    /** Newest release, skipped because it lacks the package the manifest names. */
    skipped?: string;
}

export type Resolution =
    | ({ kind: 'ready' } & Picked)
    | { kind: 'unavailable'; code: number; reason: string }
    | { kind: 'noRelease' }
    | { kind: 'noAsset'; message: string }
    | { kind: 'offline'; rateLimitedUntil: number | null };

export interface PortView {
    port: Port;
    resolution: Resolution;
    install: Install | null;
    installedPresent: boolean;
    pinned: string | null;
    runtimes: RuntimeStatus[];
    hasVendorVariants: boolean;
    rollback: string | null;
}

export interface RuntimeStatus {
    name: string;
    label: string | null;
    present: boolean | null;
    auto: boolean;
    applies: boolean;
    source: string | null;
    winget: boolean;
}

export interface RuntimeProgress {
    id: string;
    name: string;
    done: number;
    total: number | null;
    line: string | null;
    finished: boolean;
}

export interface VersionItem {
    tag: string;
    published: string | null;
    test: boolean;
}

export interface Progress {
    id: string;
    phase: 'baixando' | 'conferindo' | 'instalando' | 'copiando' | 'removendo' | 'pronto';
    done: number;
    total: number | null;
}

export interface Issue {
    blocking: boolean;
    text: string;
}

export interface NewsItem {
    id: string;
    date: string;
    title: string;
    text: string;
    link: string | null;
    port: string | null;
}

export interface Story {
    id: string;
    date: string;
    category: string;
    title: string;
    dek: string;
    link: string;
}

export interface NewsView {
    news: { next: string[]; items: NewsItem[] };
    stale: boolean;
    read: string[];
    portwatch: Story[];
    portwatchError: string | null;
}

export interface Card {
    id: string;
    name: string;
    summary: string;
    highlights: string[];
    blockers: string[];
    gpu: string[];
    basedOn: string[];
    proof: { label: string; url: string } | null;
    takedown: {
        date: string | null;
        url: string | null;
        code: number | null;
        dmca: boolean;
        lastScore: number | null;
    } | null;
}

export interface OutsideView {
    repo: string | null;
    unavailable: string | null;
}

export interface CardView {
    card: Card | null;
    stale: boolean;
    report: string | null;
}

export interface SixmView {
    installed: string | null;
    present: boolean;
    latest: string | null;
    gameDir: boolean;
}

export interface SixmPortView {
    status: 'noEngine' | 'noLoader' | 'absent' | 'incomplete' | 'installed';
    build: number | null;
    removable: boolean;
    shared: string | null;
    onlyFrom6m: boolean;
    problem: string | null;
}

export interface ModWorks {
    build: string;
    name: string;
    yes: number;
    n: number;
}

export interface Mod {
    id: string;
    name: string;
    repo: string;
    url: string | null;
    categories: string[];
    likes: number;
    stars: number;
    lead: string;
    image: string | null;
    licence: string | null;
    release: string | null;
    archived: boolean;
    works: ModWorks[];
}

export interface ModsView {
    updated: string;
    saved: number;
    stale: boolean;
    pick: string | null;
    mods: Mod[];
    installable: { id: string; repo: string; asset: string; note: string; host?: string }[];
    installs: Record<
        string,
        { tag: string; file: string; sha256: string | null; off: boolean; extra: string[]; fromPc: string | null }
    >;
    /** `fits`: the catalog mods this port can load (Yotikz loads only .dll). */
    ports: { id: string; name: string; fits: string[] }[];
}

export interface Server {
    name: string;
    description: string;
    tags: string[];
    join: string;
    players: number;
    maxPlayers: number | null;
    version: number | null;
    seen: number | null;
    key: string | null;
    fingerprint: string | null;
    platform: 'fastermp' | 'vimp' | 'americasm' | 'leonidamp';
    /** `join` é uma página para abrir no navegador, não um endereço. */
    web: boolean;
    access: 'whitelist' | 'password' | null;
    portuguese: boolean;
}

export interface PinnedServer {
    name: string;
    discord: string | null;
    sponsored: boolean;
    server: Server | null;
}

export interface ServersView {
    saved: number;
    stale: boolean;
    /** Só o FasterMP respondeu. */
    partial: boolean;
    featured: PinnedServer[];
    servers: Server[];
}

export type Page =
    | { name: 'ranking' }
    | { name: 'port'; id: string }
    | { name: 'mods' }
    | { name: 'coming' }
    | { name: 'servers' }
    | { name: 'news' }
    | { name: 'settings' };

export interface LabStats {
    days: number;
    testers: number;
    reports: number;
    hours: number | null;
    fpsN: number;
    fpsMedian: number | null;
    fpsP25: number | null;
    fpsP75: number | null;
    byCard: { card: string; n: number; median: number }[];
    daily: { day: string; n: number; median: number }[];
    crashFree: number;
    sessions: number;
    crashesPerHour: number | null;
    vram: { gb: number; reports: number; out: number }[];
    vramOut: number;
    vramAnswered: number;
}

export interface StatsView {
    stats: LabStats | null;
    mine: string | null;
}

export interface Estimate {
    fps: number;
    low: number;
    high: number;
    reports: number;
    basis: string;
    vramOut: number;
    vramOf: number;
}

export interface EstimatesView {
    gpu: string | null;
    card: string | null;
    cpu: string | null;
    estimates: Record<string, Estimate>;
}

export interface Coming {
    id: string;
    name: string;
    repo: string | null;
    repoUrl: string | null;
    endorsements: number;
    created: number | null;
    devs: string[];
    body: string;
    gallery: { url: string; show: boolean }[];
    inLauncher: string | null;
}

export interface ComingList {
    needed: number;
    builds: Coming[];
}

export interface ModRelease {
    version: string;
    channel: 'release' | 'beta' | 'alpha';
    published: number | null;
    url: string | null;
    ports: string[];
    changelog: string;
}

export interface ExitView {
    id: string;
    code: string | null;
    advice: { problem: string; action: string } | null;
}

export interface LogChunk {
    text: string;
    next: number;
}

export interface SaveBackup {
    name: string;
    created: number;
    reason: string;
    size: number;
    label: string | null;
}

export interface SavesView {
    known: boolean;
    dir: string | null;
    exists: boolean;
    shared: string[];
    backups: SaveBackup[];
    keep: number;
}

export interface Compat {
    port: string;
    author: boolean;
    yes: number;
    n: number;
    verdict: 'works' | 'broken' | 'unknown';
}

export interface ModPreview {
    unverified: boolean;
    compat: Compat;
    dest: string;
    replaces: boolean;
    removes: string | null;
    note: string;
}

export interface PortMod {
    id: string;
    name: string;
    tag: string;
    file: string;
    off: boolean;
    compat: Compat;
    fromPc: boolean;
    files: number;
}

export interface ShortcutInfo {
    exe: string;
    args: string;
}

export interface PickedMod {
    file: string;
    ports: { id: string; name: string }[];
}

export interface LocalPreview {
    name: string;
    files: { dest: string; replaces: boolean; keeps: boolean }[];
    leftOut: string[];
}

export interface LocalInstalled {
    name: string;
    kept: string[];
}

export type Undo =
    | { do: 'rollback' }
    | { do: 'install'; tag: string }
    | { do: 'mod'; id: string; on: boolean }
    | { do: 'option'; key: string; value: string | null };

export interface SinceView {
    changes: { text: string; button: string | null; undo: Undo | null }[];
    offerNoMods: boolean;
}

export interface PortModsView {
    dir: string | null;
    files: number;
    parked: boolean;
    mods: PortMod[];
    others: ForeignFile[];
    profiles: ModProfile[];
    active: string | null;
    altered: boolean;
}

export interface ForeignFile {
    name: string;
    size: number;
    off: boolean;
}

export interface ModProfile {
    name: string;
    on: number;
    missing: string[];
    fresh: string[];
}

export interface SessionFps {
    avg: number;
    low1: number | null;
    low5?: number | null;
    worstMs?: number | null;
    samples: number;
}

export interface Session {
    port: string;
    tag: string;
    start: number;
    seconds: number;
    code: number | null;
    stopped: boolean;
    crashed: boolean;
    fps: SessionFps | null;
    noMods: boolean;
    vramMb?: number | null;
    ramMb?: number | null;
}

export interface ShaderView {
    canPrepare: boolean;
    duration: string;
    fromSessions: boolean;
    last: { at: number; stale: boolean } | null;
    cache: { path: string; size: number; shared: string[] } | null;
}

export interface ShaderProgress {
    done: number;
    total: number;
    step: 'shaders' | 'pipelines' | null;
    secondsLeft: number | null;
}

export type ShaderOutcome = { kind: 'done' } | { kind: 'stopped' } | { kind: 'failed'; message: string };

export interface SessionHistory {
    seconds: number;
    versions: { tag: string; sessions: number; seconds: number; crashes: number; fpsAvg: number | null }[];
    recent: Session[];
}

export interface LaunchOption {
    key: string;
    label: string;
    kind: 'arg' | 'flag' | 'env';
    name: string;
    values: { value: string; label: string }[];
    help: string;
    source: string;
}

export interface CommandView {
    options: LaunchOption[];
    chosen: Record<string, string>;
    text: string | null;
}

export interface PcCheck {
    label: string;
    value: string;
    status: 'ok' | 'warn' | 'bad' | 'info';
    help: string;
}

export interface Pick {
    id: string;
    name: string;
    reasons: string[];
}

export interface Released {
    id: string;
    name: string;
    tag: string;
}

export interface KeyRow {
    id: string;
    label: string;
    group: string;
    keys: string[];
    default: string[];
}

export interface KeysView {
    path: string;
    exists: boolean;
    problem: string | null;
    note: string;
    mouse: number[];
    rows: KeyRow[];
    sensitivity: { name: string; default: number; min: number; max: number } | null;
    sensitivityValue: number | null;
    invert: boolean | null;
    shared: string[];
}

export type KeyChange =
    | { type: 'bind'; action: string; vk: number }
    | { type: 'clear' | 'default'; action: string }
    | { type: 'sensitivity'; value: number }
    | { type: 'invert'; value: boolean };
