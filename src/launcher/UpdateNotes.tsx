import { For } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { SectionTitle } from '@/components/SectionTitle';
import { Markdown } from '@/launcher/Markdown';
import { boot, markNotesSeen, portName, shownTag } from '@/launcher/store';
import { t } from '@/lib/i18n';

/** The notes of the version each port changed to. Opened only by the person; reading marks them seen. */
export function UpdateNotes(props: { ids: string[] }) {
    // Read once: closing marks them seen, and they leave the settings.
    const list = props.ids.flatMap((id) => {
        const notes = boot()?.settings.updateNotes[id];
        return notes ? [{ id, ...notes }] : [];
    });
    const close = () => markNotesSeen(props.ids);

    return (
        <Modal title={t('O que mudou')} onClose={close} actions={<Button onClick={close}>{t('Fechar')}</Button>}>
            <div class="-mx-2 flex max-h-[50vh] flex-col gap-5 overflow-y-auto px-2">
                <For each={list}>
                    {(n) => (
                        <div class="flex flex-col gap-2">
                            <SectionTitle>
                                {portName(n.id)} {shownTag(n.tag)}
                            </SectionTitle>
                            <Markdown text={n.notes} />
                        </div>
                    )}
                </For>
            </div>
        </Modal>
    );
}
