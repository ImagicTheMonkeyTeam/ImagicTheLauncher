import type {
    Boot,
    CatalogView,
    ComingList,
    Compat,
    Estimate,
    EstimatesView,
    LabStats,
    LaunchOption,
    ModRelease,
    ModsView,
    PortView,
    Resolution,
    Row,
    SaveBackup,
    Section,
    Server,
    Session,
    StatsView,
    VendorStat
} from '@/launcher/types';
import type { Lang } from '@/lib/i18n';
import manifest from '../../data/manifest.json';
import news from '../../data/news.json';
import changelogMd from '../../NOVIDADES.md?raw';
import community from '../../src-tauri/tests/fixtures/community.json';
import labBuilds from '../../src-tauri/tests/fixtures/lab-builds.json';
import labMods from '../../src-tauri/tests/fixtures/lab-mods.json';
import labSamples from '../../src-tauri/tests/fixtures/lab-samples.json';
import labStats from '../../src-tauri/tests/fixtures/lab-stats-vodka.json';
import modsFixture from '../../src-tauri/tests/fixtures/mods.json';
import serversFixture from '../../src-tauri/tests/fixtures/servers.json';
import trackerFixture from '../../src-tauri/tests/fixtures/tracker.json';

const scenario = new URLSearchParams(location.search).get('cenario') ?? '';
// ?falha=saves_view,port_mods: esses comandos falham, para ver cada estado de erro.
const failing = (new URLSearchParams(location.search).get('falha') ?? '').split(',');
const wait = <T>(value: T, ms = 250) => new Promise<T>((resolve) => setTimeout(() => resolve(value), ms));

let discordOn: boolean | null = null;
// ?idioma=en
let LANGUAGE = new URLSearchParams(location.search).get('idioma') as Lang | null;
let gamepadOn: boolean | null = null;
let autoUpdateOn: boolean | null = null;
let followingIds: string[] = ['clancy-larp'];
let followAnnounced = false;
let cancelDownload: (() => void) | null = null;
const runtimesDone = new Set<string>();
const MAKER: Record<string, string> = {
    agility: 'Microsoft',
    dlss: 'NVIDIA',
    streamline: 'NVIDIA',
    fsr: 'AMD',
    sdl3: 'SDL'
};
const emit = (name: string, detail: unknown) => window.dispatchEvent(new CustomEvent(`mock:${name}`, { detail }));
const modsInstalled = new Set<string>(
    scenario === 'vazio' ? [] : ['vodka/gta-vi-achievements', 'vodka/worldsmith-trainer-vi']
);
const modsOff = new Set<string>(['vodka/worldsmith-trainer-vi']);
// ?cenario=queda starts with a mod from a file already there.
let localMod = scenario === 'queda' || scenario === 'arquivo';
let portSixm = scenario === 'sixm-instalado';
let shortcutAsked = scenario === 'atalho';
const MOD_NAMES: Record<string, string> = {
    'gta-vi-achievements': 'GTA VI Achievements',
    vicenativeels: 'ViceNativeELS',
    'worldsmith-trainer-vi': 'WorldSmith Trainer VI'
};
const compat = (id: string, port: string): Compat => {
    if (id === 'gta-vi-achievements') return { port, author: true, yes: 41, n: 44, verdict: 'works' };
    if (id === 'vicenativeels') return { port, author: false, yes: 1, n: 6, verdict: 'broken' };
    return { port, author: false, yes: 1, n: 1, verdict: 'unknown' };
};
const otherPlatforms = () =>
    (
        [
            ['vimp', 'Vice City Roleplay [BR]', '203.0.113.10:22005', 88, 'whitelist', true],
            ['vimp', 'Freeroam Europe', '203.0.113.11:22005', 41, null, false],
            ['americasm', 'AmericasM Brasil', 'https://americasm.tech/join/abc123', 63, 'password', true],
            ['americasm', 'Downtown Racing', '198.51.100.7:30120', 12, null, false],
            ['leonidamp', 'Leonida Nights', '198.51.100.20:7777', 27, 'password', false],
            ['leonidamp', 'Sandbox PT-BR', '198.51.100.21:7777', 5, null, true]
        ] as const
    ).map(([platform, name, join, players, access, portuguese]) => ({
        name,
        description: 'Servidor de exemplo.',
        tags: portuguese ? ['br', 'roleplay'] : ['freeroam'],
        join,
        players,
        maxPlayers: 128,
        version: null,
        seen: null,
        key: null,
        fingerprint: null,
        platform,
        web: join.startsWith('https://'),
        access,
        languages: (portuguese ? ['pt'] : ['en']) as Lang[]
    })) satisfies Server[];
let notesSeen = false;
const updated = new Set<string>();
let sessionDone = false;
const mockOptions: Record<string, Record<string, string>> = { 'clancy-larp': { console: 'series-s', fps: '60' } };
const SESSIONS: Session[] = [
    {
        port: 'vodka',
        tag: 'v0.7.7',
        start: 1766171000,
        seconds: 3120,
        code: 0,
        stopped: false,
        crashed: false,
        fps: { avg: 41.3, low1: 27.4, low5: 31.9, worstMs: 118, samples: 412 },
        noMods: false,
        vramMb: 9830,
        ramMb: 14540
    },
    {
        port: 'vodka',
        tag: 'v0.7.7',
        start: 1766160000,
        seconds: 1460,
        code: -1073741819,
        stopped: false,
        crashed: true,
        fps: { avg: 37.2, low1: null, samples: 180 },
        noMods: true
    },
    {
        port: 'vodka',
        tag: 'v0.7.6',
        start: 1766080000,
        seconds: 5400,
        code: 0,
        stopped: false,
        crashed: false,
        fps: null,
        noMods: false
    }
];
const IMAGE = /^https:\/\/(raw\.githubusercontent\.com|github\.com|(private-)?user-images\.githubusercontent\.com)\//;

type RawMod = {
    id: string;
    name?: string;
    repo: string;
    forge?: string;
    repoUrl?: string;
    category?: string;
    also?: string[];
    likes?: number;
    hidden?: string;
    works?: { build: string; name?: string; yes: number; n: number }[];
    gh?: {
        lead?: string;
        description?: string;
        image?: string | null;
        stars?: number;
        licence?: string | null;
        release?: { tag: string } | null;
        archived?: boolean;
    } | null;
};

function modsView(): ModsView {
    const mods = (modsFixture.mods as unknown as RawMod[])
        .filter((m) => !m.hidden)
        .map((m) => ({
            id: m.id,
            name: m.name ?? m.id,
            repo: m.repo,
            url: m.forge ? (m.repoUrl ?? null) : `https://github.com/${m.repo}`,
            categories: [m.category ?? 'other', ...(m.also ?? [])],
            likes: m.likes ?? 0,
            stars: m.gh?.stars ?? 0,
            lead: (m.gh?.lead || m.gh?.description || '').slice(0, 400),
            image: m.gh?.image && IMAGE.test(m.gh.image) ? m.gh.image : null,
            licence: m.gh?.licence ?? null,
            release: m.gh?.release?.tag ?? null,
            archived: !!m.gh?.archived,
            works: (m.works ?? [])
                .map((w) => ({ build: w.build, name: w.name ?? w.build, yes: w.yes, n: w.n }))
                .sort((a, b) => b.n - a.n)
        }))
        .sort((a, b) => b.likes - a.likes || b.stars - a.stars);
    const installs: ModsView['installs'] = {};
    for (const key of modsInstalled)
        installs[key] = {
            tag: key.endsWith('achievements') ? 'v3.1.0' : 'v1.1.0',
            file: '',
            sha256: null,
            off: modsOff.has(key),
            extra: [],
            fromPc: null
        };
    if (localMod)
        Object.assign(installs, {
            'vodka/pc:meumod-1.2': {
                tag: 'do PC',
                file: 'vodka\\mods\\MeuMod.asi',
                sha256: null,
                off: false,
                extra: ['vodka\\mods\\Comum.dll'],
                fromPc: 'MeuMod-1.2'
            }
        });
    return {
        updated: modsFixture.updated,
        saved: Date.now() / 1000 - 600,
        stale: scenario === 'antigo',
        pick: modsFixture.pick.id,
        mods,
        installable: manifest.mods,
        installs,
        ports: scenario === 'vazio' ? [] : [{ id: 'vodka', name: 'VODKA', fits: manifest.mods.map((m) => m.id) }]
    };
}
const GAME = 'E:\\Jogos\\MeuJogo.v1.0.2.1';
const INSTALLED: Record<string, string> =
    scenario === 'vazio'
        ? {}
        : {
              vodka: 'v0.7.6',
              'clancy-larp': scenario === 'seguido' ? 'v1.9.8' : 'v1.9.9',
              'victory-sandbar': 'v0.3.2',
              kelvaroq: 'v0.3.1-test.46',
              radeoncity: 'v0.6.0'
          };

type Raw = Record<string, unknown> & {
    name?: string;
    repo?: string | null;
    status?: string;
    lab?: { score?: number; playable?: boolean };
    gta?: { fps?: number; vramGb?: number; ramGb?: number };
    byVendor?: Record<string, VendorStat>;
    worksShare?: number;
    crashesPerHour?: number | null;
    testers?: number;
    burst?: boolean;
    need?: { perf: number; cards: number; render: number; memory: number } | null;
    fpsRange?: number[] | null;
    features?: Record<string, number | null>;
    withEvidence?: number;
};

function rows(): Row[] {
    const ports = new Set(manifest.ports.map((p) => p.id));
    return Object.entries(community.builds as Record<string, Raw>)
        .map(([id, b]) => {
            const nvidia = b.byVendor?.NVIDIA ?? null;
            return {
                id,
                name: b.name ?? id,
                repo: b.repo ?? null,
                retired: b.status === 'retired',
                score: b.lab?.score ?? null,
                playable: !!b.lab?.playable,
                fps: b.gta?.fps ?? null,
                nvidia,
                amd: b.byVendor?.AMD ?? null,
                intel: b.byVendor?.Intel ?? null,
                works: b.worksShare ?? null,
                crashesPerHour: b.crashesPerHour ?? null,
                vramGb: b.gta?.vramGb ?? null,
                ramGb: b.gta?.ramGb ?? null,
                testers: b.testers ?? 0,
                held: b.status === 'held' || (scenario === 'selos' && id === 'vodka'),
                burst: !!b.burst,
                need: b.need ?? null,
                fpsRange: (b.fpsRange as [number, number] | undefined) ?? null,
                features: Object.fromEntries(
                    Object.entries(b.features ?? {}).filter((e): e is [string, number] => e[1] != null)
                ),
                withEvidence: b.withEvidence ?? 0,
                fpsMine: (nvidia && nvidia.reports > 0 ? nvidia.fps : null) ?? b.gta?.fps ?? null,
                fits: !!b.lab?.playable && (b.gta?.vramGb ?? 0) <= 12.6 && (b.gta?.ramGb ?? 0) <= 33,
                fitNote:
                    (b.gta?.vramGb ?? 0) > 12.6
                        ? `Pede ${b.gta?.vramGb} GB de memória de vídeo; o seu PC tem 12 GB.`
                        : null,
                down: id === 'victory-bogdy',
                installable: ports.has(id),
                installed: INSTALLED[id] ?? null
            };
        })
        .sort((a, b) => (b.score ?? -1) - (a.score ?? -1) || b.testers - a.testers);
}

function changelog(): Section[] {
    const sections: Section[] = [];
    for (const line of changelogMd.split(/\r?\n/)) {
        const head = line.match(/^## v(\S+) · (.+)$/);
        if (head) sections.push({ version: head[1], date: head[2].trim(), items: [] });
        const item = line.match(/^- (?:(NOVO|CORRIGIDO|MELHOROU):?\s+)?(.+)$/);
        if (item && sections.length) sections[sections.length - 1].items.push({ tag: item[1] ?? null, text: item[2] });
    }
    return sections;
}

const NOTES = `## Novidades
- **Menos travadas** ao entrar no mundo aberto.
- Correção de vazamento de memória na troca de área.
- Novo atalho \`F9\` para mostrar o FPS.

### Como atualizar
1. Feche o jogo.
2. Clique em *Atualizar*.

Detalhes em [notas completas](https://github.com/skuza-oss/vodka/releases) <b>sem HTML</b>.

\`\`\`
vodka.exe run game_scarlett_master.exe --execute
\`\`\`

## Correções
- Áudio voltava picotado depois de pausar.`;

function view(id: string): PortView {
    const port = manifest.ports.find((p) => p.id === id);
    if (!port) throw 'Port não encontrado na nossa lista.';
    const tags: Record<string, string> = { vodka: 'v0.7.7', 'clancy-larp': 'v1.9.9', kelvaroq: 'v0.3.1-test.46' };
    const blocked: Record<string, number> = {
        cnf: 451,
        'larp-amd': 451,
        darner: 451,
        'eikkapine-s-amd-victory-build': 404
    };
    const tag = tags[id] ?? 'v1.2.0';
    const resolution: Resolution = blocked[id]
        ? {
              kind: 'unavailable',
              code: blocked[id],
              reason:
                  blocked[id] === 451
                      ? 'Indisponível: o repositório foi bloqueado (DMCA).'
                      : 'Indisponível: o autor removeu o repositório.'
          }
        : {
              kind: 'ready',
              tag,
              title: tag,
              notes: NOTES,
              published: '2026-12-16T18:20:00Z',
              test: tag.includes('-test'),
              stale: false,
              variant: 'any',
              asset: {
                  name: Object.values(port.variants)[0].asset.replace('{version}', tag.replace(/^v/, '')),
                  url: 'https://example.invalid',
                  size: 187_400_000,
                  sha256: 'a'.repeat(64)
              }
          };
    const installed = INSTALLED[id];
    return {
        port: {
            tagPrefix: '',
            stableOnly: false,
            exe: [],
            note: '',
            runtimes: [],
            ...port
        } as unknown as PortView['port'],
        resolution,
        install: installed
            ? {
                  tag: installed,
                  exe: `${port.subdir}\\${port.exe?.[0] ?? 'port.exe'}`,
                  asset: 'x.zip',
                  size: 1,
                  sha256: null,
                  variant: 'any',
                  previous: id === 'vodka' ? 'v0.7.5' : null,
                  installedAt: 0,
                  exeSha256: 'b'.repeat(64)
              }
            : null,
        installedPresent: !!installed,
        pinned: null,
        runtimes: [
            ...(port.runtimes ?? []).map((name, i) => {
                const def = (manifest.runtimes as Record<string, { label: string; nvidiaOnly?: boolean }>)[name];
                const auto = 'runtimeDir' in port && !!def;
                return {
                    name,
                    label: auto ? def.label : null,
                    present: installed ? runtimesDone.has(id) || i % 3 !== 2 : null,
                    auto,
                    applies: !(auto && def.nvidiaOnly && scenario === 'amd'),
                    source: auto ? MAKER[name.split('@')[0]] : null,
                    winget: false
                };
            }),
            ...(('winget' in port ? port.winget : []) ?? []).map((w) => ({
                name: w.id,
                label: w.label,
                present: runtimesDone.has(id),
                auto: true,
                applies: true,
                source: 'Microsoft',
                winget: true
            }))
        ],
        hasVendorVariants: 'nvidia' in port.variants && 'amd' in port.variants,
        rollback: installed && id === 'vodka' ? 'v0.7.6' : null
    };
}

type Effort = (typeof trackerFixture.efforts)[number];
type Nuked = {
    lab?: string;
    effort?: string;
    repo?: string;
    at?: string;
    cause?: string;
    url?: string;
    last?: { score?: number };
};

function card(id: string) {
    const repo = (
        manifest.ports.find((p) => p.id === id)?.repo ??
        (community.builds as Record<string, Raw>)[id]?.repo ??
        ''
    ).toLowerCase();
    const efforts = trackerFixture.efforts as Effort[];
    const e = efforts.find((x) => x.repo?.toLowerCase() === repo) ?? efforts.find((x) => x.id === id);
    const n = (trackerFixture.nukedBuilds as Nuked[]).find(
        (x) => (e && x.effort === e.id) || x.repo?.toLowerCase() === repo || x.lab === id
    );
    if (!e && !n?.lab) return null;
    const stats = e?.stats as { missingStatus?: number; dmca?: { date: string; url: string } } | undefined;
    const name = (x: string) => efforts.find((f) => f.id === x)?.name ?? x;
    return {
        id: e?.id ?? n?.lab ?? id,
        name: e?.name ?? id,
        summary: e?.summary ?? '',
        highlights: e?.highlights ?? [],
        blockers: e?.blockers ?? [],
        gpu: (e?.gpu as string[] | undefined) ?? [],
        basedOn: ((e?.basedOn as string[] | null | undefined) ?? []).map(name),
        proof: (e?.proof as { label: string; url: string } | null | undefined) ?? null,
        takedown:
            stats?.missingStatus || stats?.dmca || n
                ? {
                      date: n?.at ?? stats?.dmca?.date ?? null,
                      url: n?.url ?? stats?.dmca?.url ?? null,
                      code: stats?.missingStatus ?? null,
                      dmca: n?.cause === 'dmca' || stats?.missingStatus === 451 || !!stats?.dmca,
                      lastScore: n?.last?.score ?? null
                  }
                : null
    };
}

const stories = () =>
    trackerFixture.news
        .map((n) => ({
            id: n.id,
            date: n.date,
            category: n.category,
            title: n.title,
            dek: n.dek,
            link: `https://portwatch-vi.xyz/news/${n.id}`
        }))
        .sort((a, b) => b.date.localeCompare(a.date));

let sixmInstalled: string | null = scenario === 'vazio' ? null : scenario === 'sixm-antigo' ? 'p11.200' : null;

let logStep = 0;
let backupKeep = 10;
const NOW = Math.floor(Date.parse('2026-12-19T21:40:00Z') / 1000);
const BACKUPS: SaveBackup[] = [
    { name: `${NOW - 600}-jogar.zip`, created: NOW - 600, reason: 'jogar', size: 4_812_000, label: null },
    { name: `${NOW - 86_400}-atualizar.zip`, created: NOW - 86_400, reason: 'atualizar', size: 4_790_000, label: null },
    { name: `${NOW - 90_000}-manual.zip`, created: NOW - 90_000, reason: 'manual', size: 4_760_000, label: null },
    {
        name: `${NOW - 260_000}-importado.zip`,
        created: NOW - 260_000,
        reason: 'importado',
        size: 3_120_000,
        label: null
    }
];
if (scenario === 'muitos') {
    for (let i = 1; i <= 8; i++)
        BACKUPS.push({
            name: `${NOW - 300_000 * i}-jogar.zip`,
            created: NOW - 300_000 * i,
            reason: 'jogar',
            size: 4_000_000 + i * 1000,
            label: i === 2 ? 'Antes da missão do banco' : null
        });
}
type MockProfile = { name: string; mods: Record<string, boolean> };
let profiles: MockProfile[] =
    scenario === 'perfis'
        ? [
              { name: 'Corrida', mods: { 'gta-vi-achievements': true, 'worldsmith-trainer-vi': false } },
              { name: 'Fotos', mods: { vicenativeels: true, 'worldsmith-trainer-vi': true } }
          ]
        : [];
let activeProfile: string | null = scenario === 'perfis' ? 'Corrida' : null;
const foreignOff = new Set<string>(['Antigo.dll']);
const installedMods = () => [...modsInstalled].filter((k) => k.startsWith('vodka/')).map((k) => k.slice(6));
const PORT_LOG = `[vodka] v0.7.7 (skuza-oss/vodka)
[vodka] jogo: E:\\Jogos\\MeuJogo.v1.0.2.1\\game_scarlett_master.exe (1.0.2.1)
[vodka] placa: NVIDIA GeForce RTX 4070 (12 GB), driver 591.44
[vodka] D3D12 Agility SDK 1.618.2 carregado de .\\D3D12Core.dll
[vodka] DLSS 4.5 pronto (nvngx_dlss.dll)
[vodka] carregando data.rpf, packs.rpf, script.rpf
[vodka] shaders: 1832 de 1832 no cache
[vodka] modo: Series X, 2560x1440, DLSS Qualidade
[vodka] mods: 1 carregado (gta-vi-achievements.asi)
[vodka] FPS 71 | CPU 38% | VRAM 9.1 GB
[vodka] FPS 68 | CPU 41% | VRAM 9.3 GB
[vodka] save: slot 1 gravado
[vodka] FPS 74 | CPU 36% | VRAM 9.2 GB
`;
let mockPlaying: string | null = scenario === 'jogando' || scenario === 'queda' ? 'vodka' : null;
const COPIES = [
    { dir: GAME, title: 'Meu jogo', version: '1.0.2.1' },
    { dir: 'E:\\Backup\\MeuJogo.v1.0.1.0', title: 'Meu jogo', version: '1.0.1.0' }
];

const boot = (): Boot => ({
    version: '0.1.0',
    settings: {
        gameDir: scenario === 'vazio' ? null : GAME,
        vendor: null,
        selected: 'vodka',
        installs:
            scenario === 'vazio' || scenario === 'assistente'
                ? {}
                : {
                      [GAME.toLowerCase()]: {
                          vodka: {
                              tag: 'v0.7.6',
                              exe: 'vodka\\vodka.exe',
                              asset: 'vodka-win64.zip',
                              size: 1,
                              sha256: null,
                              variant: 'any',
                              previous: null,
                              installedAt: 0,
                              exeSha256: null
                          },
                          ...(scenario === 'seguido'
                              ? {
                                    'clancy-larp': {
                                        tag: 'v1.9.8',
                                        exe: 'clancy-larp\\larp.exe',
                                        asset: 'larp.zip',
                                        size: 1,
                                        sha256: null,
                                        variant: 'any',
                                        previous: null,
                                        installedAt: 0,
                                        exeSha256: null
                                    }
                                }
                              : {})
                      }
                  },
        pinned: {},
        lastSeenVersion: '0.1.0',
        readNews: [],
        discord: discordOn,
        language: LANGUAGE,
        gamepad: gamepadOn,
        backupKeep,
        wizardDone: scenario !== 'assistente',
        options: { vodka: { console: 'series-s' } },
        updateNotes: Object.fromEntries(
            (notesSeen ? [] : scenario === 'notas' ? ['vodka'] : [...updated]).map((id) => [
                id,
                { tag: id === 'vodka' ? 'v0.7.6' : (INSTALLED[id] ?? ''), notes: NOTES }
            ])
        ),
        autoUpdate: autoUpdateOn,
        following: followingIds,
        seenTags: {}
    },
    system: {
        gpu: 'NVIDIA GeForce RTX 4070',
        vendor: 'nvidia',
        vramGb: 11.6,
        ramGb: 31.9,
        cpu: 'AMD Ryzen 7 5800X3D 8-Core Processor'
    },
    vendor: 'nvidia',
    publicRepo: false,
    whatsNew: scenario === 'novidades' ? changelog() : [],
    playing: mockPlaying,
    discordReady: true,
    language: LANGUAGE ?? 'pt',
    game: scenario === 'vazio' ? null : { dir: GAME, title: 'Meu jogo', version: '1.0.2.1' }
});

function statsView(id: string): StatsView {
    if (id !== 'vodka' || scenario === 'semdados') return { stats: null, mine: null };
    const on = labStats.modes.on;
    const stats: LabStats = {
        days: labStats.days,
        testers: on.testers,
        reports: on.reports,
        hours: on.hours,
        fpsN: on.fps.n,
        fpsMedian: on.fps.median,
        fpsP25: on.fps.p25,
        fpsP75: on.fps.p75,
        byCard: on.fps.byCard,
        daily: on.fps.daily,
        crashFree: on.crashes.crashFree,
        sessions: on.crashes.sessions,
        crashesPerHour: on.crashes.perHour,
        vram: on.vram.byCap.map((c) => ({ gb: c.gb, reports: c.reports, out: c.out })),
        vramOut: on.vram.out,
        vramAnswered: on.vram.answered
    };
    if (scenario === 'poucos')
        return {
            stats: { ...stats, fpsN: 9, reports: 9, byCard: stats.byCard.slice(0, 3), daily: stats.daily.slice(-4) },
            mine: 'RTX 4070'
        };
    return { stats, mine: 'RTX 4070' };
}

const quantile = (sorted: number[], q: number) => {
    const pos = q * (sorted.length - 1);
    const lo = Math.floor(pos);
    const hi = Math.ceil(pos);
    return Math.round((sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo)) * 10) / 10;
};

function estimates(): EstimatesView {
    const card = labSamples.gpus.indexOf('RTX 4070');
    const out: Record<string, Estimate> = {};
    for (const b of labSamples.builds) {
        const rows = (b.modes.on as (number | null)[][]).filter((r) => r[0] === card && r[3] !== 2);
        const fps = rows
            .map((r) => r[5])
            .filter((f): f is number => f != null)
            .sort((x, y) => x - y);
        if (fps.length < 3) continue;
        out[b.id] = {
            fps: quantile(fps, 0.5),
            low: quantile(fps, 0.1),
            high: quantile(fps, 0.9),
            reports: fps.length,
            basis: 'PCs com a mesma placa',
            vramOut: rows.filter((r) => ((r[7] ?? 0) & 4) !== 0).length,
            vramOf: rows.length
        };
    }
    return { gpu: 'NVIDIA GeForce RTX 4070', card: 'RTX 4070', cpu: 'Ryzen 7 5800X3D', estimates: out };
}

type RawBuild = {
    id: string;
    name: string;
    repo: string | null;
    status: string;
    endorsements: number;
    endorse_points: number;
    created_at: number;
    about?: { devs?: { name: string }[]; body?: string; gallery?: string[] | null } | null;
};

function coming(): ComingList {
    const ports = manifest.ports.map((p) => p.repo.toLowerCase());
    const url = (repo: string | null) =>
        !repo
            ? null
            : /^[\w.-]+\/[\w.-]+$/.test(repo)
              ? `https://github.com/${repo}`
              : /^(gitlab\.com|codeberg\.org)\//.test(repo)
                ? `https://${repo}`
                : null;
    return {
        needed: labBuilds.endorsementsNeeded,
        builds: (scenario === 'vazio' ? [] : (labBuilds.builds as RawBuild[]))
            .filter((b) => b.status === 'nominated')
            .sort(
                (a, b) =>
                    b.endorse_points - a.endorse_points ||
                    b.endorsements - a.endorsements ||
                    b.created_at - a.created_at
            )
            .map((b) => ({
                id: b.id,
                name: b.name,
                repo: b.repo,
                repoUrl: url(b.repo),
                endorsements: b.endorsements,
                created: Math.floor(b.created_at / 1000),
                devs: (b.about?.devs ?? []).map((d) => d.name),
                body: b.about?.body ?? '',
                gallery: (b.about?.gallery ?? [])
                    .filter((u) => u.startsWith('https://'))
                    .map((u) => ({ url: u, show: IMAGE.test(u) })),
                inLauncher: b.repo && ports.includes(b.repo.toLowerCase()) ? b.id : null
            }))
    };
}

type RawRelease = {
    version: string;
    channel: string;
    publishedAt: number;
    externalUrl: string | null;
    ports: string[];
    changelog: string | null;
};

function modReleases(): Record<string, ModRelease[]> {
    const out: Record<string, ModRelease[]> = {};
    for (const m of labMods.mods as { id: string; releases: RawRelease[] | null }[]) {
        const list = (m.releases ?? [])
            .map((r) => ({
                version: r.version,
                channel: (['beta', 'alpha'].includes(r.channel) ? r.channel : 'release') as ModRelease['channel'],
                published: Math.floor(r.publishedAt / 1000),
                url: r.externalUrl,
                ports: r.ports,
                changelog: r.changelog ?? ''
            }))
            .sort((a, b) => b.published - a.published);
        if (list.length) out[m.id] = list;
    }
    return out;
}

const keyRow = (id: string, label: string, keys: string[], group = 'a pé') => ({
    id,
    label,
    group,
    keys,
    default: keys
});
const keysView = {
    shared: [] as string[],
    path: `${GAME}\\Ports\\vodka\\controls.ini`,
    exists: scenario !== 'teclas-novo',
    problem: scenario === 'teclas-ruim' ? 'Não entendemos este arquivo, então não vamos mexer nele.' : null,
    note: '',
    mouse: [1, 2, 4, 5, 6],
    rows: ['teclas-novo', 'teclas-ruim'].includes(scenario)
        ? []
        : [
              keyRow('move_up', 'Andar para frente', ['W']),
              keyRow('sprint', 'Correr', ['Shift', 'Enter']),
              keyRow('jump', 'Pular', ['Space']),
              keyRow('cover', 'Proteger-se', ['Q', 'Mouse5']),
              keyRow('interact', 'Interagir', ['E']),
              keyRow('map', 'Mapa', []),
              keyRow('handbrake', 'Freio de mão', ['Space'], 'veículo')
          ],
    sensitivity: { name: 'sensitivity', default: 1, min: 0.05, max: 10 },
    sensitivityValue: 1,
    invert: false
};

export async function mock(command: string, args: Record<string, unknown> = {}): Promise<unknown> {
    if (failing.includes(command)) return wait(null, 300).then(() => Promise.reject(`Falha simulada em ${command}.`));
    switch (command) {
        case 'boot':
            return boot();
        case 'catalog':
            if (scenario === 'offline') return Promise.reject('Sem conexão com o PortWatch e nenhum dado guardado.');
            if (scenario === 'carregando') return new Promise(() => {});
            return wait<CatalogView>({
                updated: community.updated,
                testers: community.totals.testers,
                reports: community.totals.reports,
                saved: Date.now() / 1000 - 3600,
                stale: scenario === 'antigo',
                rows: rows()
            });
        case 'manifest_load':
            return { source: 'embutido', ports: manifest.ports, removedNotice: null, lab: scenario !== 'semlab' };
        case 'port_view':
            return wait(view(String(args.id)), 400);
        case 'port_versions':
            return wait([
                { tag: 'v0.8.0-pre.1', published: '2026-12-17T10:00:00Z', test: true },
                { tag: 'v0.7.7', published: '2026-12-16T18:20:00Z', test: false },
                { tag: 'v0.7.6', published: '2026-12-12T12:00:00Z', test: false },
                { tag: 'v0.7.5', published: '2026-12-08T09:00:00Z', test: false }
            ]);
        case 'game_check':
            return scenario === 'problemas'
                ? [
                      { blocking: true, text: 'Faltam arquivos na pasta do jogo: script.rpf.' },
                      {
                          blocking: false,
                          text: 'A pasta do jogo está dentro do OneDrive. Isso costuma dar problema; prefira outra pasta.'
                      }
                  ]
                : [];
        case 'news_load':
            if (scenario === 'carregando') return new Promise(() => {});
            return wait({
                news,
                stale: scenario === 'antigo',
                read: [],
                portwatch: scenario === 'offline' || scenario === 'vazio' ? [] : stories(),
                portwatchError: scenario === 'offline' ? 'Sem conexão com o PortWatch e nenhum dado guardado.' : null
            });
        case 'port_card':
            if (scenario === 'offline') return Promise.reject('Sem conexão com o PortWatch e nenhum dado guardado.');
            return wait(
                {
                    card: card(String(args.id)),
                    stale: scenario === 'antigo',
                    report: `https://portwatch-vi.xyz/lab/#report/${args.id}`
                },
                300
            );
        case 'port_outside': {
            const repo = (community.builds as Record<string, Raw>)[String(args.id)]?.repo ?? '';
            const code = card(String(args.id))?.takedown?.code;
            return wait({
                repo: /^[\w.-]+\/[\w.-]+$/.test(repo) ? repo : null,
                unavailable:
                    code === 451
                        ? 'Indisponível: o repositório foi bloqueado (DMCA).'
                        : code === 404
                          ? 'Indisponível: o autor removeu o repositório.'
                          : null
            });
        }
        case 'sixm_view':
            if (scenario === 'carregando') return new Promise(() => {});
            return wait({
                installed: sixmInstalled,
                present: !!sixmInstalled,
                latest: scenario === 'offline' ? null : 'build 214',
                gameDir: scenario !== 'vazio'
            });
        case 'sixm_open':
            return null;
        case 'sixm_port_view':
            return wait({
                status: scenario === 'sixm-sem-loader' ? 'noLoader' : portSixm ? 'installed' : 'absent',
                build: portSixm ? 214 : null,
                removable: portSixm,
                shared: null,
                onlyFrom6m: false,
                problem: null
            });
        case 'sixm_port_install':
            return wait(null, 1500).then(() => {
                portSixm = true;
                return null;
            });
        case 'sixm_port_remove':
            portSixm = false;
            return wait(null);
        case 'changelog':
            return changelog();
        case 'game_detect':
            return wait(scenario === 'vazio' ? [] : COPIES, 600);
        case 'game_choose':
            return { dir: String(args.path), message: null };
        case 'saves_progress':
            return args.id === 'semsave'
                ? null
                : wait({ name: 'Missão de exemplo', percent: 37.5, saved: Math.floor(Date.now() / 1000) - 7200 });
        case 'keys_view':
            return args.id === 'vodka' ? wait(structuredClone(keysView)) : null;
        case 'keys_change': {
            const change = args.change as { type: string; action?: string; vk?: number; value?: number & boolean };
            const row = keysView.rows.find((r) => r.id === change.action);
            if (row) {
                const vk = change.vk ?? 0;
                const names: Record<number, string> = { 1: 'Mouse1', 2: 'Mouse2', 32: 'Space', 16: 'Shift' };
                row.keys =
                    change.type === 'bind'
                        ? [names[vk] ?? String.fromCharCode(vk)]
                        : change.type === 'clear'
                          ? []
                          : row.default;
            }
            if (change.type === 'sensitivity') keysView.sensitivityValue = Number(change.value);
            if (change.type === 'invert') keysView.invert = Boolean(change.value);
            return wait(structuredClone(keysView));
        }
        case 'playing':
            return scenario === 'queda' ? null : mockPlaying;
        case 'port_launch':
            if (scenario === 'exe-mudou' && !args.force)
                return wait(
                    'O executável do port mudou desde a instalação (antivírus, outro programa ou uma cópia por cima). Repare para baixar de novo da release oficial e conferir.'
                );
            mockPlaying = String(args.id);
            return wait(null);
        case 'port_stop':
            mockPlaying = null;
            sessionDone = true;
            return null;
        case 'session_last':
            if (!sessionDone) return null;
            sessionDone = false;
            return { ...SESSIONS[0], report: 'https://portwatch-vi.xyz/lab/#report/vodka' };
        case 'sessions_view': {
            const mine = scenario === 'vazio' || args.id !== 'vodka' ? [] : SESSIONS;
            return {
                seconds: mine.reduce((t, x) => t + x.seconds, 0),
                versions: mine.length
                    ? [
                          { tag: 'v0.7.7', sessions: 2, seconds: 4580, crashes: 1, fpsAvg: 40.1 },
                          { tag: 'v0.7.5', sessions: 1, seconds: 5400, crashes: 0, fpsAvg: 37.4 }
                      ]
                    : [],
                recent: mine
            };
        }
        case 'shaders_view': {
            const id = String(args.id);
            return wait({
                canPrepare: id === 'vodka' || id === 'clancy-larp',
                duration: 'cerca de 3 minutos numa RX 7800 XT; em alguns casos, bem mais.',
                fromSessions: true,
                last: id === 'vodka' ? { at: 1766171000, stale: true } : null,
                cache:
                    id === 'vodka'
                        ? {
                              path: 'X:\\Users\\Joao\\AppData\\Local\\larp\\cache',
                              size: 4831838208,
                              shared: ['Legend', 'VICE-CORE']
                          }
                        : null
            });
        }
        case 'shaders_prepare': {
            const id = String(args.id);
            const tick = (done: number) =>
                window.dispatchEvent(
                    new CustomEvent('mock:shader-progress', {
                        detail: { id, progress: { done, total: 94000, step: 'pipelines', secondsLeft: 100 } }
                    })
                );
            setTimeout(() => tick(31200), 500);
            return wait({ kind: 'done' }, 60_000);
        }
        case 'shaders_stop':
        case 'shaders_clear':
            return wait(null);
        case 'port_command':
        case 'set_option': {
            const id = String(args.id);
            const port = manifest.ports.find((p) => p.id === id) as { options?: LaunchOption[] } | undefined;
            if (args.key) {
                mockOptions[id] = mockOptions[id] ?? {};
                const mine = mockOptions[id];
                if (args.value == null) delete mine[String(args.key)];
                else mine[String(args.key)] = String(args.value);
            }
            const chosen = mockOptions[id] ?? {};
            const opts = port?.options ?? [];
            const env = opts
                .filter((o) => o.kind === 'env' && chosen[o.key])
                .map((o) => `set ${o.name}=${chosen[o.key]}`);
            const extra = opts
                .filter((o) => o.kind !== 'env' && chosen[o.key])
                .flatMap((o) => (o.kind === 'arg' ? [o.name, chosen[o.key]] : [chosen[o.key]]));
            const exe = `${GAME}\\${id}\\${id}.exe`;
            const line = [exe, 'run', `${GAME}\\game_scarlett_master.exe`, '--execute', ...extra].join(' ');
            return { options: opts, chosen, text: INSTALLED[id] ? [...env, line].join('\n') : null };
        }
        case 'wizard_done':
            return null;
        case 'recommend':
            return wait(
                scenario === 'vazio'
                    ? null
                    : {
                          id: 'vodka',
                          name: 'VODKA',
                          reasons: [
                              'Nota 93,0 no PortWatch, a maior entre os ports que cabem no seu PC.',
                              'Quanto vou rodar: ≈ 30 FPS (provável de 20 a 35), por 24 relatos (PCs com a mesma placa). Estimativa, não garantia.',
                              'O que funciona: 98% na nota dos testers, 0,14 quedas por hora.',
                              'Pede 11 GB de memória de vídeo; a sua placa tem 12 GB.'
                          ]
                      },
                600
            );
        case 'pc_check':
            return wait(
                [
                    {
                        label: 'Memória total',
                        value: '23,9 GB (15,9 GB de RAM + 8,0 GB de paginação)',
                        status: 'warn',
                        help: 'Pouca para o VODKA, que pede 32 GB de RAM. Em Configurações avançadas do sistema > Desempenho > Avançado > Memória virtual, deixe o Windows gerenciar o arquivo de paginação e reinicie.'
                    },
                    {
                        label: 'Disco do jogo',
                        value: 'E: é um HD',
                        status: 'warn',
                        help: 'Em HD o jogo carrega devagar e engasga. Mova a pasta do jogo para um SSD e escolha a nova pasta em Configurações.'
                    },
                    {
                        label: 'Windows',
                        value: 'Windows 10 Pro 22H2 (build 19045)',
                        status: 'warn',
                        help: 'No Windows 10 o port precisa do D3D12Core.dll (Agility SDK) na pasta dele. Use Instalar runtimes na página do port.'
                    },
                    {
                        label: 'D3D12',
                        value: 'nível 12_2',
                        status: 'ok',
                        help: 'A placa atende o nível 12_0 que os ports pedem.'
                    },
                    {
                        label: 'Resizable BAR',
                        value: 'não confirmado',
                        status: 'warn',
                        help: 'O driver não informa o heap de upload que só existe com Resizable BAR ligado. Se a placa e a placa-mãe têm suporte, ligue Resizable BAR (Smart Access Memory na AMD) no BIOS.'
                    },
                    {
                        label: 'TDR',
                        value: '2 s (padrão do Windows)',
                        status: 'info',
                        help: 'Tempo que o Windows espera a placa antes de reiniciar o driver. Se o jogo fecha com "placa reiniciada" (DXGI_ERROR_DEVICE_REMOVED) em cenas pesadas, você pode aumentar TdrDelay (DWORD, em segundos) em HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers. O launcher não mexe no registro.'
                    },
                    {
                        label: 'Driver de vídeo',
                        value: 'NVIDIA GeForce RTX 4070 · 591.44 (32.0.15.9144)',
                        status: 'info',
                        help: 'Driver antigo é a causa mais comum de falha ao abrir. Atualize pelo app ou site do fabricante da placa.'
                    }
                ],
                700
            );
        case 'play_pending':
            return shortcutAsked;
        case 'play_take': {
            const asked = shortcutAsked;
            shortcutAsked = false;
            return asked ? 'vodka' : null;
        }
        case 'shortcut_info':
            return {
                exe: 'X:\\Users\\Joao\\AppData\\Local\\ImagicTheLauncher\\imagicthelauncher.exe',
                args: `--play ${args.id}`
            };
        case 'shortcut_create':
            return wait('X:\\Users\\Joao\\Desktop\\Jogar VODKA.lnk');
        case 'crash_changes':
            return wait({
                changes: [
                    {
                        text: 'Versão do port: v0.7.5 → v0.7.6.',
                        button: 'Voltar para a v0.7.5',
                        undo: { do: 'rollback' }
                    },
                    {
                        text: 'Mod ViceNativeELS foi instalado.',
                        button: 'Desligar',
                        undo: { do: 'mod', id: 'vicenativeels', on: false }
                    },
                    {
                        text: 'Opção Console: Xbox Series X → Xbox Series S.',
                        button: 'Voltar a opção',
                        undo: { do: 'option', key: 'console', value: null }
                    }
                ],
                offerNoMods: false
            });
        case 'modfile_pick':
            return wait({ file: 'MeuMod-1.2.zip', ports: [{ id: 'vodka', name: 'VODKA' }] });
        case 'modfile_preview':
            return wait({
                name: 'MeuMod-1.2',
                files: [
                    { dest: `${GAME}\\vodka\\mods\\MeuMod.asi`, replaces: false, keeps: false },
                    { dest: `${GAME}\\vodka\\mods\\Comum.dll`, replaces: true, keeps: false },
                    { dest: `${GAME}\\vodka\\mods\\MeuMod.ini`, replaces: true, keeps: true }
                ],
                leftOut: ['MeuMod-1.2/LEIAME.txt']
            });
        case 'modfile_install':
            localMod = true;
            return wait({ name: 'MeuMod-1.2', kept: ['MeuMod.ini'] }, 500);
        case 'port_mods': {
            const port = String(args.id);
            if (port !== 'vodka') return { dir: null, files: 0, parked: false, mods: [] };
            const mods = [...modsInstalled]
                .filter((k) => k.startsWith('vodka/'))
                .map((k) => {
                    const id = k.slice(6);
                    return {
                        id,
                        name: MOD_NAMES[id] ?? id,
                        tag: id.endsWith('achievements') ? 'v3.1.0' : 'v1.1.0',
                        file: `vodka\\mods\\${id}`,
                        off: modsOff.has(k),
                        compat: compat(id, port),
                        fromPc: false,
                        files: 1
                    };
                });
            if (localMod)
                mods.push({
                    id: 'pc:meumod-1.2',
                    name: 'MeuMod-1.2',
                    tag: 'do PC',
                    file: 'vodka\\mods\\MeuMod.asi',
                    off: modsOff.has('vodka/pc:meumod-1.2'),
                    compat: compat('', port),
                    fromPc: true,
                    files: 2
                });
            const others =
                scenario === 'vazio'
                    ? []
                    : ['Antigo.dll', 'TrainerSolto.asi'].map((name, i) => ({
                          name,
                          size: 1_200_000 * (i + 1),
                          off: foreignOff.has(name)
                      }));
            const list = profiles.map((p) => ({
                name: p.name,
                on: Object.entries(p.mods).filter(([id, on]) => on && installedMods().includes(id)).length,
                missing: Object.keys(p.mods)
                    .filter((id) => !installedMods().includes(id))
                    .map((id) => MOD_NAMES[id] ?? id),
                fresh: installedMods()
                    .filter((id) => !(id in p.mods))
                    .map((id) => MOD_NAMES[id] ?? id)
            }));
            const current = profiles.find((p) => p.name === activeProfile);
            const altered =
                !!current && installedMods().some((id) => !modsOff.has(`vodka/${id}`) !== !!current.mods[id]);
            return wait({
                dir: `${GAME}\\vodka\\mods`,
                files: mods.length + others.length + 1,
                parked: false,
                mods,
                others,
                profiles: list,
                active: activeProfile,
                altered
            });
        }
        case 'port_file_toggle':
            if (args.on) foreignOff.delete(String(args.name));
            else foreignOff.add(String(args.name));
            return null;
        case 'profile_save': {
            const name = String(args.name).trim();
            const saved = {
                name,
                mods: Object.fromEntries(installedMods().map((id) => [id, !modsOff.has(`vodka/${id}`)]))
            };
            if (args.replace) profiles = profiles.map((p) => (p.name === name ? saved : p));
            else if (profiles.some((p) => p.name === name)) throw `Já existe um perfil chamado ${name}.`;
            else profiles.push(saved);
            activeProfile = name;
            return null;
        }
        case 'profile_apply': {
            const p = profiles.find((x) => x.name === args.name);
            for (const id of installedMods()) {
                if (p?.mods[id]) modsOff.delete(`vodka/${id}`);
                else modsOff.add(`vodka/${id}`);
            }
            activeProfile = String(args.name);
            return null;
        }
        case 'profile_rename':
            profiles = profiles.map((p) => (p.name === args.name ? { ...p, name: String(args.to).trim() } : p));
            if (activeProfile === args.name) activeProfile = String(args.to).trim();
            return null;
        case 'profile_delete':
            profiles = profiles.filter((p) => p.name !== args.name);
            if (activeProfile === args.name) activeProfile = null;
            return null;
        case 'saves_label': {
            const b = BACKUPS.find((x) => x.name === args.name);
            if (b) b.label = String(args.label) || null;
            return null;
        }
        case 'mod_toggle': {
            const key = `${args.port}/${args.id}`;
            if (args.on) modsOff.delete(key);
            else modsOff.add(key);
            return null;
        }
        case 'mod_preview': {
            const id = String(args.id);
            const entry = manifest.mods.find((m) => m.id === id);
            return wait({
                compat: compat(id, String(args.port)),
                dest: `${GAME}\\vodka\\mods\\${entry?.asset ?? id}`,
                replaces: false,
                removes: null,
                unverified: !!(entry as { host?: string } | undefined)?.host,
                note: entry?.note ?? ''
            });
        }
        case 'port_exit':
            return scenario === 'queda'
                ? {
                      id: 'vodka',
                      code: '0xC0000135',
                      advice: {
                          problem: 'Falta uma DLL que o port precisa (0xC0000135).',
                          action: 'Na página do port, use Instalar runtimes (inclui o Visual C++ da Microsoft quando o port pede).'
                      }
                  }
                : null;
        case 'port_log': {
            logStep += 400;
            const text = PORT_LOG.slice(0, Math.min(PORT_LOG.length, logStep));
            const from = typeof args.from === 'number' ? args.from : 0;
            return { text: text.slice(from), next: text.length };
        }
        case 'saves_view': {
            const known = ['vodka', 'clancy-larp', 'kelvaroq', 'yotikz'].includes(String(args.id));
            return wait({
                known,
                dir: known ? 'X:\\Users\\Joao\\AppData\\Local\\larp\\data\\7952987A' : null,
                exists: known,
                shared: args.id === 'vodka' ? ['VODKA RDNA', 'Port Gellhorn'] : [],
                backups: known && scenario !== 'vazio' ? BACKUPS : [],
                keep: backupKeep
            });
        }
        case 'saves_sources': {
            const empty = scenario === 'sem-save';
            return wait({
                dir: 'X:\\Users\\Joao\\AppData\\Local\\clancy\\data\\7952987A',
                hasSaves: !empty,
                sources: [
                    {
                        id: 'vodka',
                        names: ['VODKA', 'VODKA RDNA', 'Port Gellhorn'],
                        dir: 'X:\\Users\\Joao\\AppData\\Local\\larp\\data\\7952987A',
                        newest: NOW - 4000,
                        size: 4_812_000,
                        sameFormat: false
                    },
                    {
                        id: 'kelvaroq',
                        names: ['Kelvaroq'],
                        dir: 'X:\\Users\\Joao\\AppData\\Local\\Kelvaroq\\data\\7952987A',
                        newest: NOW - 500_000,
                        size: 1_100_000,
                        sameFormat: false
                    }
                ]
            });
        }
        case 'notes_seen':
            notesSeen = true;
            return null;
        case 'adopt_pick': {
            const id = String(args.id);
            return wait({
                path: 'E:\\Downloads antigos\\MeuPort',
                dest: `${GAME}\\${id}`,
                inPlace: false,
                exe: `${id}.exe`,
                size: 187_400_000,
                files: 214
            });
        }
        case 'adopt_confirm':
            INSTALLED[args.id as string] = 'desconhecida';
            return wait(null, 900);
        case 'disk_usage':
            return wait(
                {
                    ports: [
                        { id: 'vodka', name: 'VODKA', current: 1_460_000_000, previous: 1_390_000_000 },
                        { id: 'clancy-larp', name: 'Clancy LARP', current: 412_000_000, previous: 0 },
                        { id: 'fastermp', name: '6M', current: 16_000_000, previous: 0 }
                    ],
                    backups: 34_000_000,
                    downloads: 188_000_000,
                    disks: [{ name: 'E:\\', free: 61_000_000_000 }]
                },
                500
            );
        case 'downloads_clear':
            return wait('Downloads guardados apagados: 179,3 MB liberados.', 500);
        case 'previous_clear':
            return wait('Versões anteriores apagadas: 1,3 GB liberados.', 500);
        case 'saves_backup':
        case 'saves_restore':
        case 'saves_transfer':
            return wait(true, 500);
        case 'set_backup_keep':
            backupKeep = Number(args.keep);
            return backupKeep;
        case 'logs_pack':
            return wait('%APPDATA%\\ImagicTheLauncher\\suporte\\imagic-logs-1766160000.zip', 500);
        case 'set_language':
            LANGUAGE = (args.language as Lang | null) ?? null;
            return LANGUAGE ?? 'pt';
        case 'set_discord':
            discordOn = !!args.on;
            return null;
        case 'set_auto_update':
            autoUpdateOn = !!args.on;
            return null;
        case 'set_follow':
            followingIds = [...followingIds.filter((f) => f !== args.id), ...(args.on ? [String(args.id)] : [])];
            return null;
        case 'follow_check':
            if (followAnnounced || !followingIds.includes('clancy-larp')) return [];
            followAnnounced = true;
            return wait([{ id: 'clancy-larp', name: 'Clancy LARP', tag: 'v1.9.9' }], 400);
        case 'servers_load': {
            if (scenario === 'offline')
                return Promise.reject('Sem conexão com a lista de servidores e nenhum dado guardado.');
            if (scenario === 'carregando') return new Promise(() => {});
            const all =
                scenario === 'vazio'
                    ? []
                    : (
                          serversFixture.servers.map((s) => ({
                              name: s.name,
                              description: s.description,
                              tags: s.tags.slice(0, 8),
                              join: s.join,
                              players: s.players.length,
                              maxPlayers: s.max_players || null,
                              version: s.version,
                              seen: s.seen,
                              key: s.key,
                              fingerprint: s.fingerprint,
                              platform: 'fastermp',
                              web: false,
                              access: null,
                              languages: (s.tags.includes('br') || s.name.includes('[BR]') ? ['pt'] : []) as Lang[]
                          })) as Server[]
                      )
                          .concat(scenario === 'parcial' ? [] : otherPlatforms())
                          .sort((a, b) => b.players - a.players);
            // ?cenario=muitos: o tamanho da lista real, para sentir rolagem e busca.
            if (scenario === 'muitos')
                for (let i = 0; all.length < 342; i++) all.push({ ...all[i], name: `${all[i].name} ${i + 2}` });
            const live = scenario === 'servidor-offline' ? undefined : all.find((s) => s.key?.startsWith('ea06fc99'));
            return wait({
                saved: Date.now() / 1000 - 1800,
                stale: scenario === 'antigo',
                partial: scenario === 'parcial',
                featured: [
                    {
                        name: '[BR] SIXBR | O PIONEIRO DO FASTERMP NO BRASIL',
                        discord: 'https://discord.gg/wVWdybWn6d',
                        sponsored: false,
                        server: live ?? null
                    }
                ],
                servers: all.filter((s) => s !== live)
            });
        }
        case 'mods_load':
            if (scenario === 'offline') return Promise.reject('Sem conexão com o PortWatch e nenhum dado guardado.');
            if (scenario === 'carregando') return new Promise(() => {});
            return wait(modsView());
        case 'lab_stats':
        case 'lab_estimates':
        case 'lab_builds':
        case 'lab_mods':
            if (scenario === 'offline') return Promise.reject('Sem conexão com o PortWatch e nenhum dado guardado.');
            if (scenario === 'carregando') return new Promise(() => {});
            if (command === 'lab_stats') return wait(statsView(String(args.id)), 500);
            if (command === 'lab_estimates') return wait(estimates(), 400);
            if (command === 'lab_builds') return wait(coming(), 300);
            return wait(modReleases(), 300);
        case 'mod_install':
            modsInstalled.add(`${args.port}/${args.id}`);
            return wait(null, 900);
        case 'mod_remove':
            if (String(args.id).startsWith('pc:')) localMod = false;
            modsInstalled.delete(`${args.port}/${args.id}`);
            return wait(null, 300);
        case 'runtimes_install': {
            const id = String(args.id);
            const item = String(args.name ?? 'Microsoft.VCRedist.2015+.x64');
            const line = (text: string) =>
                emit('runtime-progress', { id, name: item, done: 0, total: null, line: text });
            line(`winget install --id ${item} --exact --silent --accept-package-agreements --accept-source-agreements`);
            line(
                'Encontrado Pacotes Redistribuíveis do Visual C++ v14 (x64) [Microsoft.VCRedist.2015+.x64] Versão 14.52.37029.0'
            );
            line('Baixando https://aka.ms/vc14/vc_redist.x64.exe');
            line('Hash do instalador verificado com êxito');
            if (scenario === 'runtimes-erro') {
                line('Iniciando a instalação do pacote...');
                line('O instalador falhou com o código de saída: 1223');
                line('A instalação foi cancelada: o pedido de permissão do Windows (UAC) foi negado ou fechado.');
                return wait(null, 600).then(() =>
                    Promise.reject(
                        `A instalação foi cancelada: o pedido de permissão do Windows (UAC) foi negado ou fechado. Log: X:\\Users\\Joao\\AppData\\Roaming\\ImagicTheLauncher\\logs\\runtimes-${id}.log`
                    )
                );
            }
            runtimesDone.add(id);
            return wait(null, 1500);
        }
        case 'port_install':
            if (args.id === 'fastermp') {
                for (const [i, done] of [0, 1_800_000, 3_900_000, 5_226_882].entries())
                    setTimeout(
                        () => emit('install-progress', { id: 'fastermp', phase: 'baixando', done, total: 5_226_882 }),
                        i * 300
                    );
                return wait(null, 1500).then(() => {
                    sixmInstalled = 'build 214';
                    return { tag: 'build 214' };
                });
            }
            return new Promise<null>((resolve, reject) => {
                const id = String(args.id);
                const steps = [0, 9_000_000, 21_000_000, 33_000_000].map((done, i) =>
                    setTimeout(
                        () => emit('install-progress', { id, phase: 'baixando', done, total: 33_000_000 }),
                        i * 700
                    )
                );
                const finish = setTimeout(() => resolve(null), 3000);
                cancelDownload = () => {
                    for (const t of [...steps, finish]) clearTimeout(t);
                    reject('Download cancelado. Na próxima vez ele continua de onde parou.');
                };
            })
                .finally(() => {
                    cancelDownload = null;
                })
                .then(() => ({
                    tag:
                        (args.tag as string | null) ??
                        (view(String(args.id)).resolution as { tag?: string }).tag ??
                        'v0.7.7'
                }))
                .then((r) => {
                    if (INSTALLED[args.id as string]) updated.add(args.id as string);
                    INSTALLED[args.id as string] = r.tag;
                    return r;
                });
        case 'install_cancel':
            cancelDownload?.();
            return wait(null, 50);
        case 'update_check':
            return wait(scenario === 'atualizar' || scenario === 'portatil-novo' ? '9.9.9' : null);
        case 'storage_info':
            return wait(
                {
                    portable: scenario.startsWith('portatil'),
                    dir: scenario.startsWith('portatil')
                        ? 'E:\\ImagicTheLauncher\\dados'
                        : 'X:\\Users\\Joao\\AppData\\Roaming\\ImagicTheLauncher',
                    warning:
                        scenario === 'sem-gravar'
                            ? 'Sem permissão para gravar em E:\\ImagicTheLauncher. O launcher abriu no modo normal e nada foi apagado. Mova a pasta dele para um local onde você possa gravar.'
                            : null,
                    releases: 'https://github.com/ImagicTheMonkeyTeam/ImagicTheLauncher/releases/latest'
                },
                50
            );
        case 'data_open':
            return wait(null, 50);
        case 'set_gamepad':
            gamepadOn = args.on as boolean;
            return wait(null, 50);
        case 'update_install':
            for (const [i, done] of [0, 4_000_000, 9_000_000, 14_000_000].entries())
                setTimeout(
                    () => emit('update-progress', { id: 'launcher', phase: 'baixando', done, total: 14_000_000 }),
                    i * 400
                );
            return wait(null, 2000);
        case 'port_rollback':
            return wait({ tag: 'v0.7.6' }, 600);
        case 'port_uninstall':
            if (!args.dry) delete INSTALLED[args.id as string];
            return wait(
                { dir: `${GAME}\\${args.id}`, savesInside: args.id === 'vodka', savesKnown: args.id !== 'leila' },
                args.dry ? 100 : 600
            );
        default:
            return null;
    }
}
