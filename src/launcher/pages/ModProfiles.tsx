import { createSignal, For, Show } from 'solid-js';
import { Button } from '@/components/Button';
import { Modal } from '@/components/Modal';
import { Note } from '@/components/Note';
import { Tag } from '@/components/Tag';
import { pushBanner } from '@/launcher/store';
import type { ModProfile, PortModsView } from '@/launcher/types';
import { call, reason } from '@/lib/api';
import { t, tn } from '@/lib/i18n';

type Dialog = { kind: 'save' } | { kind: 'rename' | 'delete' | 'apply'; profile: ModProfile };

/** Named sets of which installed mods are on: save, switch in one click, rename and delete. */
export function ModProfiles(props: {
    id: string;
    view: PortModsView;
    locked: boolean;
    onWorking: (working: boolean) => void;
    onDone: () => Promise<unknown>;
    /** The header button that opens "save". */
    ref: (open: () => void) => void;
}) {
    const [dialog, setDialog] = createSignal<Dialog | null>(null);
    const [name, setName] = createSignal('');
    props.ref(() => {
        setName('');
        setDialog({ kind: 'save' });
    });
    const run = async (command: string, args: Record<string, unknown>, ok: string) => {
        setDialog(null);
        props.onWorking(true);
        try {
            await call(command, { id: props.id, ...args });
            pushBanner({ id: `profile:${props.id}`, tone: 'success', text: ok });
        } catch (error) {
            pushBanner({ id: `profile:${props.id}`, tone: 'danger', text: reason(error) });
        } finally {
            await props.onDone();
            props.onWorking(false);
        }
    };
    const apply = (p: ModProfile) =>
        run('profile_apply', { name: p.name }, t('Perfil {name} em uso.', { name: p.name }));
    const use = (p: ModProfile) => {
        if (p.missing.length || p.fresh.length) setDialog({ kind: 'apply', profile: p });
        else apply(p);
    };
    const save = () =>
        name().trim() &&
        run('profile_save', { name: name(), replace: false }, t('Perfil {name} salvo.', { name: name().trim() }));
    const rename = (p: ModProfile) =>
        name().trim() && run('profile_rename', { name: p.name, to: name() }, t('Perfil renomeado.'));

    const field = (submit: () => void) => (
        <label class="flex flex-col gap-1.5">
            {t('Nome do perfil')}
            <input
                type="text"
                maxLength={40}
                class="h-10 rounded-field px-3 text-ink outline-none panel focus:border-flame"
                value={name()}
                onInput={(e) => setName(e.currentTarget.value)}
                onKeyDown={(e) => e.key === 'Enter' && submit()}
            />
        </label>
    );
    const cancel = () => (
        <Button kind="outline" onClick={() => setDialog(null)}>
            {t('Cancelar')}
        </Button>
    );

    return (
        <>
            <Show when={props.view.profiles.length}>
                <div class="flex flex-col gap-1.5">
                    <For each={props.view.profiles}>
                        {(p) => {
                            const active = () => props.view.active === p.name;
                            const altered = () => active() && props.view.altered;
                            return (
                                <div class="flex min-h-12 shrink-0 items-center gap-3 rounded-field px-4 py-1 text-sm panel">
                                    <span class="flex min-w-0 flex-1 flex-col gap-0.5">
                                        <b class="truncate text-strong" title={p.name}>
                                            {p.name}
                                        </b>
                                        <span class="flex items-center gap-2 text-xs whitespace-nowrap text-soft">
                                            {tn(p.on, '1 mod ligado', '{n} mods ligados')}
                                            <Show when={active()}>
                                                <Tag tone={altered() ? 'accent' : 'ok'}>
                                                    {altered() ? t('alterado') : t('em uso')}
                                                </Tag>
                                            </Show>
                                        </span>
                                    </span>
                                    <Show when={altered()}>
                                        <Button
                                            kind="outline"
                                            disabled={props.locked}
                                            title={t('Grava no perfil o que está ligado agora.')}
                                            onClick={() =>
                                                run(
                                                    'profile_save',
                                                    { name: p.name, replace: true },
                                                    t('Perfil {name} atualizado.', { name: p.name })
                                                )
                                            }
                                        >
                                            {t('Salvar mudanças')}
                                        </Button>
                                    </Show>
                                    <Button
                                        kind="outline"
                                        disabled={props.locked || (active() && !altered())}
                                        onClick={() => use(p)}
                                    >
                                        {t('Usar')}
                                    </Button>
                                    <Button
                                        kind="outline"
                                        disabled={props.locked}
                                        onClick={() => {
                                            setName(p.name);
                                            setDialog({ kind: 'rename', profile: p });
                                        }}
                                    >
                                        {t('Renomear')}
                                    </Button>
                                    <Button
                                        kind="danger"
                                        disabled={props.locked}
                                        onClick={() => setDialog({ kind: 'delete', profile: p })}
                                    >
                                        {t('Apagar')}
                                    </Button>
                                </div>
                            );
                        }}
                    </For>
                </div>
            </Show>
            <Show when={dialog()} keyed>
                {(d) =>
                    d.kind === 'save' ? (
                        <Modal
                            title={t('Salvar perfil de mods')}
                            onClose={() => setDialog(null)}
                            actions={
                                <>
                                    {cancel()}
                                    <Button disabled={!name().trim()} onClick={save}>
                                        {t('Salvar')}
                                    </Button>
                                </>
                            }
                        >
                            <p>{t('Guarda quais mods instalados pelo launcher estão ligados agora.')}</p>
                            {field(save)}
                        </Modal>
                    ) : d.kind === 'rename' ? (
                        <Modal
                            title={t('Renomear perfil')}
                            onClose={() => setDialog(null)}
                            actions={
                                <>
                                    {cancel()}
                                    <Button disabled={!name().trim()} onClick={() => rename(d.profile)}>
                                        {t('Renomear')}
                                    </Button>
                                </>
                            }
                        >
                            {field(() => rename(d.profile))}
                        </Modal>
                    ) : d.kind === 'delete' ? (
                        <Modal
                            title={t('Apagar o perfil {name}?', { name: d.profile.name })}
                            onClose={() => setDialog(null)}
                            actions={
                                <>
                                    {cancel()}
                                    <Button
                                        kind="danger"
                                        onClick={() =>
                                            run('profile_delete', { name: d.profile.name }, t('Perfil apagado.'))
                                        }
                                    >
                                        {t('Apagar')}
                                    </Button>
                                </>
                            }
                        >
                            <p>{t('Só o perfil é apagado. Os mods continuam instalados, do jeito que estão agora.')}</p>
                        </Modal>
                    ) : (
                        <Modal
                            title={t('Usar o perfil {name}?', { name: d.profile.name })}
                            onClose={() => setDialog(null)}
                            actions={
                                <>
                                    {cancel()}
                                    <Button onClick={() => apply(d.profile)}>{t('Usar')}</Button>
                                </>
                            }
                        >
                            <Show when={d.profile.fresh.length}>
                                <p>
                                    {t('Instalados depois deste perfil, vão ficar desligados: {mods}.', {
                                        mods: d.profile.fresh.join(', ')
                                    })}
                                </p>
                            </Show>
                            <Show when={d.profile.missing.length}>
                                <p>
                                    {t('Não existem mais e serão ignorados: {mods}.', {
                                        mods: d.profile.missing.join(', ')
                                    })}
                                </p>
                            </Show>
                        </Modal>
                    )
                }
            </Show>
            <Show when={props.view.profiles.length === 0 && props.view.mods.length > 1}>
                <Note>{t('Salve um perfil para trocar o conjunto de mods ligados num clique.')}</Note>
            </Show>
        </>
    );
}
