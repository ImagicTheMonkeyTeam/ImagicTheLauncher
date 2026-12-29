import { For, Match, onMount, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Meter } from '@/components/Meter';
import cancel from '@/icons/cancel-01.svg?raw';
import { Changelog } from '@/launcher/Changelog';
import { Coming } from '@/launcher/pages/Coming';
import { Mods } from '@/launcher/pages/Mods';
import { News } from '@/launcher/pages/News';
import { PortPage } from '@/launcher/pages/Port';
import { Ranking } from '@/launcher/pages/Ranking';
import { Servers } from '@/launcher/pages/Servers';
import { SettingsPage } from '@/launcher/pages/Settings';
import { Sidebar } from '@/launcher/Sidebar';
import {
    banners,
    clearBanner,
    dismissBanner,
    labOn,
    notesOpen,
    page,
    setWhatsNew,
    start,
    whatsNew,
    wizardOpen
} from '@/launcher/store';
import { UpdateNotes } from '@/launcher/UpdateNotes';
import { WindowBar } from '@/launcher/WindowBar';
import { Wizard } from '@/launcher/Wizard';
import { call } from '@/lib/api';

const TONES = {
    primary: 'border-flame/50',
    success: 'border-ok/45',
    danger: 'border-bad/50',
    neutral: 'border-edge'
};

export function App() {
    onMount(start);

    return (
        <div class="relative flex h-full w-full overflow-hidden bg-ground text-ink">
            <WindowBar />
            <Sidebar />
            <main class="relative flex min-w-0 flex-1 flex-col gap-4 px-gutter pb-gutter">
                <Switch>
                    <Match when={page().name === 'ranking'}>
                        <Ranking />
                    </Match>
                    <Match when={page().name === 'coming' && labOn()}>
                        <Coming />
                    </Match>
                    <Match when={page().name === 'mods'}>
                        <Mods />
                    </Match>
                    <Match when={page().name === 'servers'}>
                        <Servers />
                    </Match>
                    <Match when={page().name === 'news'}>
                        <News />
                    </Match>
                    <Match when={page().name === 'settings'}>
                        <SettingsPage />
                    </Match>
                    {/* Keyed: the page gets a plain id (never a stale accessor after leaving) and a fresh state per port. */}
                    <Match
                        when={(() => {
                            const p = page();
                            return p.name === 'port' ? p.id : null;
                        })()}
                        keyed
                    >
                        {(id) => <PortPage id={id} />}
                    </Match>
                </Switch>
                <Show when={banners().length}>
                    {/* In the page flow, under it: a notice never covers the end of a list or a footer. */}
                    <div class="flex shrink-0 flex-col items-end gap-2">
                        <For each={banners()}>
                            {(banner) => (
                                <div
                                    role="status"
                                    class={`w-full max-w-xl shrink-0 animate-rise overflow-hidden rounded-field border bg-panel ${TONES[banner.tone]}`}
                                >
                                    <div class="flex min-h-11 items-center gap-3 px-4 py-1.5 text-sm">
                                        <span class="line-clamp-3 min-w-0 flex-1 break-words" title={banner.text}>
                                            {banner.text}
                                        </span>
                                        <Show when={banner.action}>
                                            {(action) => (
                                                <Button
                                                    kind="outline"
                                                    onClick={() => {
                                                        // O aviso já foi atendido: não fica na tela nem recebe outro clique.
                                                        clearBanner(banner.id);
                                                        action().run();
                                                    }}
                                                >
                                                    {action().label}
                                                </Button>
                                            )}
                                        </Show>
                                        <button
                                            type="button"
                                            aria-label="Dispensar"
                                            class="cursor-pointer text-soft transition hover:text-ink"
                                            onClick={() => dismissBanner(banner.id)}
                                        >
                                            <Glyph svg={cancel} class="size-4" />
                                        </button>
                                    </div>
                                    <Show when={banner.progress?.()}>
                                        {(p) => (
                                            <Meter
                                                class={`mx-4 mb-2 ${p().total ? '' : 'animate-pulse'}`}
                                                value={p().total ? p().done / (p().total ?? 1) : 1}
                                            />
                                        )}
                                    </Show>
                                </div>
                            )}
                        </For>
                    </div>
                </Show>
            </main>
            <Show when={wizardOpen()}>
                <Wizard />
            </Show>
            <Show when={notesOpen()} keyed>
                {(ids) => <UpdateNotes ids={ids} />}
            </Show>
            <Show when={!wizardOpen() && whatsNew()}>
                {(sections) => (
                    <Changelog
                        title="O que mudou"
                        sections={sections()}
                        onClose={() => {
                            setWhatsNew(null);
                            call('mark_seen').catch(() => null);
                        }}
                    />
                )}
            </Show>
        </div>
    );
}
