import { createResource, For, Match, Show, Switch } from 'solid-js';
import { Button } from '@/components/Button';
import { Glyph } from '@/components/Glyph';
import { Note } from '@/components/Note';
import { PageHeader } from '@/components/PageHeader';
import { Placeholder } from '@/components/Placeholder';
import { SectionTitle } from '@/components/SectionTitle';
import { Tag } from '@/components/Tag';
import alert from '@/icons/circle-alert.svg?raw';
import hourglass from '@/icons/hourglass.svg?raw';
import message from '@/icons/newspaper.svg?raw';
import rocket from '@/icons/rocket.svg?raw';
import shield from '@/icons/shield.svg?raw';
import { SectionList } from '@/launcher/Changelog';
import { Markdown } from '@/launcher/Markdown';
import { following, setUnread } from '@/launcher/store';
import type { NewsItem, NewsView, Section, Story } from '@/launcher/types';
import { call, open, reason, settled } from '@/lib/api';
import { day } from '@/lib/format';
import { t } from '@/lib/i18n';

const CATEGORY: Record<string, string> = {
    Takedown: /* t */ 'Derrubada',
    Leak: /* t */ 'Vazamento',
    Safety: /* t */ 'Segurança',
    Security: /* t */ 'Segurança',
    Legal: /* t */ 'Jurídico'
};

type Entry = { date: string; ours?: NewsItem; portwatch?: Story };

const merged = (v: NewsView): Entry[] =>
    [
        ...v.news.items.map((ours) => ({ date: ours.date, ours })),
        ...v.portwatch.map((portwatch) => ({ date: portwatch.date, portwatch }))
    ].sort((a, b) => b.date.localeCompare(a.date));

function Article(props: { entry: Entry; unread: boolean }) {
    const title = () => props.entry.ours?.title ?? props.entry.portwatch?.title ?? '';
    const link = () => props.entry.ours?.link ?? props.entry.portwatch?.link ?? null;
    return (
        <article class="flex flex-col gap-3 rounded-card p-5 panel">
            <div class="flex items-center gap-3">
                <Show when={props.unread}>
                    <span class="size-2 shrink-0 rounded-full bg-flame" />
                </Show>
                <h2 class="flex-1 truncate text-lg heading" title={title()}>
                    {title()}
                </h2>
                <Show when={props.entry.ours?.port && following().includes(props.entry.ours.port)}>
                    <Tag tone="accent" title={t('Notícia de um port que você segue.')}>
                        {t('Você segue')}
                    </Tag>
                </Show>
                <span class="shrink-0 text-xs text-soft">{day(props.entry.date)}</span>
            </div>
            <Show when={props.entry.ours}>{(item) => <Markdown text={item().text} />}</Show>
            <Show when={props.entry.portwatch}>{(story) => <p class="text-sm text-soft">{story().dek}</p>}</Show>
            <div class="flex items-center gap-3">
                <Show
                    when={props.entry.portwatch}
                    fallback={<span class="text-xs text-soft">{t('Fonte: ImagicTheLauncher')}</span>}
                >
                    {(story) => (
                        <>
                            <span class="text-xs text-soft">{t('Fonte: PortWatch, em inglês')}</span>
                            <Show when={story().category}>
                                <Tag tone="plain">
                                    {CATEGORY[story().category] ? t(CATEGORY[story().category]) : story().category}
                                </Tag>
                            </Show>
                        </>
                    )}
                </Show>
                <span class="flex-1" />
                <Show when={link()}>
                    {(url) => (
                        <Button kind="outline" onClick={() => open(url())}>
                            {props.entry.portwatch ? t('Ler no PortWatch') : t('Abrir link')}
                        </Button>
                    )}
                </Show>
            </div>
        </article>
    );
}

export function News() {
    const [view, { refetch }] = createResource(() => call<NewsView>('news_load', { force: false }));
    const [log] = createResource(() => call<Section[]>('changelog'));
    const unread = (id: string) => !settled(view)?.read.includes(id);

    const markRead = () => {
        const ids = settled(view)?.news.items.map((i) => i.id) ?? [];
        if (ids.length)
            call('news_read', { ids })
                .then(() => setUnread(0))
                .catch(() => null);
    };

    return (
        <section class="flex min-h-0 flex-1 animate-appear flex-col gap-5">
            <PageHeader icon={message} title={t('Novidades')} subtitle={t('Notícias dos ports e do launcher')} />
            <Switch>
                <Match when={view.state === 'errored'}>
                    <div class="flex flex-1 flex-col items-center justify-center">
                        <Placeholder
                            icon={alert}
                            title={t('Não foi possível carregar as novidades')}
                            text={reason(view.error)}
                        />
                        <Button kind="outline" onClick={() => refetch()}>
                            {t('Tentar de novo')}
                        </Button>
                    </div>
                </Match>
                <Match when={!settled(view)}>
                    <Placeholder class="flex-1" icon={hourglass} title={t('Carregando novidades…')} />
                </Match>
                <Match when={settled(view)}>
                    {(v) => {
                        queueMicrotask(markRead);
                        return (
                            <div class="-mx-2 -mt-2 flex min-h-0 flex-1 gap-6 overflow-y-auto px-2 pt-2 pb-6">
                                <div class="flex min-w-0 flex-1 flex-col gap-4">
                                    <Show when={v().stale}>
                                        <Note>{t('Sem conexão: mostrando as novidades guardadas.')}</Note>
                                    </Show>
                                    <Show when={v().portwatchError}>
                                        {(e) => (
                                            <Note>
                                                {t('Notícias do PortWatch indisponíveis. {error}', { error: e() })}
                                            </Note>
                                        )}
                                    </Show>
                                    <Show
                                        when={merged(v()).length}
                                        fallback={
                                            <Placeholder icon={message} title={t('Nenhuma notícia por enquanto')} />
                                        }
                                    >
                                        <For each={merged(v())}>
                                            {(entry) => (
                                                <Article entry={entry} unread={!!entry.ours && unread(entry.ours.id)} />
                                            )}
                                        </For>
                                    </Show>
                                </div>
                                <aside class="flex w-[24rem] shrink-0 flex-col gap-4">
                                    <div class="flex flex-col gap-2 rounded-card bg-bad/10 p-5 border border-bad/35">
                                        <div class="flex items-center gap-2 heading">
                                            <Glyph svg={shield} class="size-5 text-bad" />
                                            {t('Cuidado com downloads falsos')}
                                        </div>
                                        <p class="text-sm text-soft">
                                            {t('Baixe só pelo launcher ou pela página oficial do autor.')}
                                        </p>
                                    </div>
                                    <Show when={v().news.next.length}>
                                        <div class="flex flex-col gap-3 rounded-card p-5 panel">
                                            <SectionTitle icon={rocket}>{t('O que vem')}</SectionTitle>
                                            <ul class="flex flex-col gap-2 text-sm text-soft">
                                                <For each={v().news.next}>{(n) => <li>{n}</li>}</For>
                                            </ul>
                                        </div>
                                    </Show>
                                    <div class="flex flex-col gap-3 rounded-card p-5 panel">
                                        <SectionTitle>{t('O que mudou no launcher')}</SectionTitle>
                                        <SectionList sections={settled(log) ?? []} />
                                    </div>
                                </aside>
                            </div>
                        );
                    }}
                </Match>
            </Switch>
        </section>
    );
}
