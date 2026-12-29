import { For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { SectionTitle } from '@/components/SectionTitle';
import { Tag } from '@/components/Tag';
import { Inline } from '@/launcher/Markdown';
import type { Section } from '@/launcher/types';
import { t } from '@/lib/i18n';

interface Props {
    title: string;
    sections: Section[];
    onClose: () => void;
}

const capitalized = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

// As etiquetas são gravadas em português nos três idiomas.
const TAG_TONE = { NOVO: 'accent', CORRIGIDO: 'ok', MELHOROU: 'plain' } as const;
const TAGS = [/* t */ 'NOVO', /* t */ 'CORRIGIDO', /* t */ 'MELHOROU'];

export function SectionList(props: { sections: Section[] }) {
    return (
        <div class="flex flex-col gap-6">
            <For each={props.sections}>
                {(section) => (
                    <div class="flex flex-col gap-1">
                        <SectionTitle>
                            v{section.version} · {section.date}
                        </SectionTitle>
                        <ul class="flex flex-col divide-y divide-line">
                            <For each={section.items}>
                                {(item) => (
                                    <li class="flex items-start gap-3 py-3 text-sm leading-relaxed text-soft">
                                        <span class="flex w-24 shrink-0">
                                            <Show when={item.tag}>
                                                {(tag) => (
                                                    <Tag tone={TAG_TONE[tag() as keyof typeof TAG_TONE] ?? 'plain'}>
                                                        {TAGS.includes(tag()) ? t(tag()) : tag()}
                                                    </Tag>
                                                )}
                                            </Show>
                                        </span>
                                        <span class="pt-0.5">
                                            <Inline text={capitalized(item.text)} />
                                        </span>
                                    </li>
                                )}
                            </For>
                        </ul>
                    </div>
                )}
            </For>
        </div>
    );
}

export function Changelog(props: Props) {
    return (
        <Modal
            title={props.title}
            onClose={props.onClose}
            actions={<Button onClick={props.onClose}>{t('Fechar')}</Button>}
        >
            <div class="-mx-2 max-h-[50vh] overflow-y-auto px-2">
                <SectionList sections={props.sections} />
            </div>
        </Modal>
    );
}
