import { createResource, For, Match, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { PageHeader } from '@/components/PageHeader';
import { Placeholder } from '@/components/Placeholder';
import { Tag } from '@/components/Tag';
import alert from '@/icons/circle-alert.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import rocket from '@/icons/rocket.svg?raw';
import { LabCredit } from '@/launcher/LabCredit';
import { Markdown } from '@/launcher/Markdown';
import { LAB_SITE, setPage } from '@/launcher/store';
import type { Coming as Build, ComingList } from '@/launcher/types';
import { call, open, reason, settled } from '@/lib/api';
import { day } from '@/lib/format';
import { t } from '@/lib/i18n';

const host = (url: string) => url.replace(/^https:\/\//, '').split('/')[0];

function ComingCard(props: { build: Build; needed: number }) {
    const b = () => props.build;
    const shown = () => b().gallery.filter((g) => g.show);
    const linked = () => b().gallery.filter((g) => !g.show);

    return (
        <article class="flex shrink-0 flex-col gap-4 rounded-card p-5 panel">
            <div class="flex items-start gap-4">
                <div class="flex min-w-0 flex-1 flex-col gap-1.5">
                    <div class="flex items-center gap-2">
                        <h2 class="truncate text-lg heading">{b().name}</h2>
                        <Tag tone="plain" title={t('Indicações de testers do PortWatch para o port entrar em teste')}>
                            {t('{n} de {needed} indicações', { n: b().endorsements, needed: props.needed })}
                        </Tag>
                    </div>
                    <span class="truncate text-xs text-soft">
                        <Show when={b().devs.length}>{t('por {names}', { names: b().devs.join(', ') })} · </Show>
                        <Show when={b().created}>
                            {(at) => t('indicado em {date}', { date: day(new Date(at() * 1000).toISOString()) })}
                        </Show>
                    </span>
                </div>
                <div class="flex shrink-0 gap-2">
                    <Show when={b().inLauncher}>
                        {(id) => (
                            <Button kind="outline" onClick={() => setPage({ name: 'port', id: id() })}>
                                {t('Abrir no launcher')}
                            </Button>
                        )}
                    </Show>
                    <Show when={b().repoUrl}>
                        {(url) => (
                            <Button kind="outline" onClick={() => open(url())}>
                                {t('Ver repositório')}
                            </Button>
                        )}
                    </Show>
                    <Button kind="outline" onClick={() => open(`${LAB_SITE}lab/`)}>
                        {t('Ver no PortWatch')}
                    </Button>
                </div>
            </div>
            <Show when={b().repo && !b().repoUrl}>
                <span class="text-xs text-soft">{t('Repositório: {repo}', { repo: b().repo ?? '' })}</span>
            </Show>
            <Show
                when={b().body}
                fallback={
                    <p class="text-sm text-soft">{t('O autor ainda não escreveu uma descrição no PortWatch.')}</p>
                }
            >
                {(body) => (
                    <div class="max-h-64 overflow-y-auto fade-tail">
                        <Markdown text={body()} />
                    </div>
                )}
            </Show>
            <Show when={shown().length}>
                <div class="-mx-1 flex gap-3 overflow-x-auto px-1 pb-1">
                    <For each={shown()}>
                        {(shot) => (
                            <button
                                type="button"
                                class="shrink-0 cursor-pointer"
                                title={t('Abrir a imagem no navegador')}
                                onClick={() => open(shot.url)}
                            >
                                <img
                                    src={shot.url}
                                    alt={t('Print de {name}', { name: b().name })}
                                    loading="lazy"
                                    referrerpolicy="no-referrer"
                                    class="h-32 w-56 rounded-field bg-lift object-cover"
                                    onError={(e) => e.currentTarget.parentElement?.remove()}
                                />
                            </button>
                        )}
                    </For>
                </div>
            </Show>
            <Show when={linked().length}>
                <div class="flex flex-wrap items-center gap-2 text-xs text-soft">
                    <span>{t('Prints em {host} (abrem no navegador):', { host: host(linked()[0].url) })}</span>
                    <For each={linked()}>
                        {(shot, i) => (
                            <button type="button" class="link" onClick={() => open(shot.url)}>
                                {i() + 1}
                            </button>
                        )}
                    </For>
                </div>
            </Show>
        </article>
    );
}

export function Coming() {
    const [view, { refetch }] = createResource(() => call<ComingList | null>('lab_builds'));

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader
                icon={rocket}
                title={t('Chegando')}
                subtitle={t('Ports indicados no Lab do PortWatch que ainda não entraram em teste')}
            />
            <Switch>
                <Match when={view.state === 'errored'}>
                    <div class="flex flex-1 flex-col items-center justify-center">
                        <Placeholder
                            icon={alert}
                            title={t('Não foi possível carregar os indicados')}
                            text={reason(view.error)}
                        />
                        <Button kind="outline" onClick={() => refetch()}>
                            {t('Tentar de novo')}
                        </Button>
                    </div>
                </Match>
                <Match when={view.loading}>
                    <Placeholder class="flex-1" icon={hourglass} title={t('Carregando os indicados…')} />
                </Match>
                <Match when={!settled(view)?.builds.length}>
                    <Placeholder class="flex-1" icon={rocket} title={t('Nenhum port indicado agora')} />
                </Match>
                <Match when={settled(view)}>
                    {(v) => (
                        <div class="-mx-2 -mt-2 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-2 pt-2 pb-6">
                            <For each={v().builds}>{(b) => <ComingCard build={b} needed={v().needed} />}</For>
                        </div>
                    )}
                </Match>
            </Switch>
            <footer class="flex shrink-0 items-center gap-4 text-xs text-soft">
                <span class="flex-1">
                    {t(
                        'Descrição e prints escritos pelo próprio autor no PortWatch. Não testamos estes ports e não há instalação por aqui.'
                    )}
                </span>
                <LabCredit href={`${LAB_SITE}lab/`} />
            </footer>
        </section>
    );
}
