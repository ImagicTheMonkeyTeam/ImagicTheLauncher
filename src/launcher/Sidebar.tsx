import { createSignal, For, Show } from 'solid-js';
import { Glyph } from '@/components/Glyph';
import { Masthead } from '@/components/Masthead';
import cpu from '@/icons/cpu.svg?raw';
import message from '@/icons/newspaper.svg?raw';
import pkg from '@/icons/package.svg?raw';
import rocket from '@/icons/rocket.svg?raw';
import settings from '@/icons/settings.svg?raw';
import ranking from '@/icons/trophy.svg?raw';
import group from '@/icons/user-group.svg?raw';
import { Changelog } from '@/launcher/Changelog';
import { boot, labOn, launcherUpdate, page, playing, portName, pushBanner, setPage, unread } from '@/launcher/store';
import type { Page, Section } from '@/launcher/types';
import { call, reason } from '@/lib/api';
import { t } from '@/lib/i18n';

export const NAV: { page: Page['name']; label: string; icon: string }[] = [
    { page: 'ranking', label: /* t */ 'Ranking', icon: ranking },
    { page: 'coming', label: /* t */ 'Chegando', icon: rocket },
    { page: 'mods', label: /* t */ 'Mods', icon: pkg },
    { page: 'servers', label: /* t */ 'Servidores', icon: group },
    { page: 'news', label: /* t */ 'Novidades', icon: message },
    { page: 'settings', label: /* t */ 'Configurações', icon: settings }
];

const VENDOR = { nvidia: 'NVIDIA', amd: 'AMD', intel: 'Intel', unknown: /* t */ 'Placa desconhecida' };

export function Sidebar() {
    const [log, setLog] = createSignal<Section[] | null>(null);
    const active = (name: Page['name']) => page().name === name || (name === 'ranking' && page().name === 'port');

    return (
        <aside class="relative flex w-60 shrink-0 flex-col gap-6 border-r border-line px-5 pb-gutter">
            <Masthead class="-mx-5 gap-3 px-7">
                <svg viewBox="0 0 22 24" class="pointer-events-none h-8 shrink-0" aria-hidden="true">
                    <defs>
                        <linearGradient id="dusk" x1="0" y1="0" x2="1" y2="1">
                            <stop offset="0" stop-color="#ff9a5a" />
                            <stop offset=".38" stop-color="#ff6f6b" />
                            <stop offset=".68" stop-color="#f9629f" />
                            <stop offset="1" stop-color="#c06be6" />
                        </linearGradient>
                    </defs>
                    <path fill="url(#dusk)" d="M7 2h5L6 22H1zM17 2h5l-6 20h-5z" />
                </svg>
                <div class="pointer-events-none flex flex-col">
                    <span class="heading text-2xl leading-none">Imagic</span>
                    <span class="text-sm leading-tight font-medium text-soft">The Launcher</span>
                </div>
            </Masthead>
            <nav class="flex flex-col gap-1.5">
                <For each={NAV.filter((item) => item.page !== 'coming' || labOn())}>
                    {(item) => (
                        <button
                            type="button"
                            aria-current={active(item.page) ? 'page' : undefined}
                            class={`flex h-11 cursor-pointer items-center gap-3 rounded-field px-3 text-sm font-medium transition-colors ${active(item.page) ? 'bg-flame/15 text-strong' : 'text-soft hover:bg-lift hover:text-ink'}`}
                            onClick={() => setPage({ name: item.page } as Page)}
                        >
                            <Glyph svg={item.icon} class={`size-5 ${active(item.page) ? 'text-flame' : ''}`} />
                            <span class="flex-1 text-left">{t(item.label)}</span>
                            <Show when={item.page === 'news' && unread() > 0}>
                                <span class="grid h-5 min-w-5 place-items-center rounded-tag bg-lift px-1.5 text-caption font-semibold">
                                    {unread()}
                                </span>
                            </Show>
                        </button>
                    )}
                </For>
            </nav>
            <div class="flex-1" />
            <Show when={playing()}>
                {(id) => (
                    <div class="flex items-center gap-2 rounded-field px-3 py-2.5 text-sm panel">
                        <span class="size-2 animate-pulse rounded-full bg-ok" />
                        <span class="truncate">{t('Jogando {name}', { name: portName(id()) })}</span>
                    </div>
                )}
            </Show>
            <Show when={boot()}>
                {(b) => (
                    <div class="flex flex-col gap-2 px-1">
                        <div class="flex items-center gap-2 text-xs text-soft">
                            <Glyph svg={cpu} class="size-4" />
                            <span class="truncate" title={b().system.gpu ?? ''}>
                                {b().system.gpu ?? t(VENDOR[b().vendor])}
                            </span>
                        </div>
                        <button
                            type="button"
                            class="w-fit cursor-pointer text-xs text-soft transition hover:text-ink"
                            onClick={() =>
                                call<Section[]>('changelog')
                                    .then(setLog)
                                    .catch((error) =>
                                        pushBanner({
                                            id: 'changelog-err',
                                            tone: 'danger',
                                            text: t('Não foi possível abrir as versões: {error}', {
                                                error: reason(error)
                                            })
                                        })
                                    )
                            }
                        >
                            v{b().version}
                            <Show when={launcherUpdate()}>
                                {(v) => (
                                    <span class="ml-2 text-flame">{t('v{version} disponível', { version: v() })}</span>
                                )}
                            </Show>
                        </button>
                    </div>
                )}
            </Show>
            <Show when={log()}>
                {/* Shown over the page like every dialog, not squeezed into the 15rem sidebar. */}
                {(sections) => <Changelog title={t('Versões')} sections={sections()} onClose={() => setLog(null)} />}
            </Show>
        </aside>
    );
}
