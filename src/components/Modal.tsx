import type { JSX } from 'solid-js';
import { Portal } from 'solid-js/web';
import { useModal } from '@/lib/hooks';

type Props = { title: string; actions: JSX.Element; onClose: () => void; children: JSX.Element };

/** Abre na área da página, seja qual for o bloco que a chamou: dentro do cabeçalho ela ficaria presa a ele. */
export const Modal = (props: Props) => (
    <Portal mount={document.querySelector('main') ?? undefined}>
        <Sheet {...props} />
    </Portal>
);

function Sheet(props: Props) {
    let sheet: HTMLElement | undefined;
    useModal(
        () => sheet,
        () => props.onClose()
    );

    return (
        <div class="absolute inset-0 z-30 grid place-items-center">
            <button
                type="button"
                aria-label="Fechar"
                class="absolute inset-0 cursor-default bg-ground/80"
                onClick={() => props.onClose()}
            />
            <section
                ref={sheet}
                role="dialog"
                aria-modal="true"
                aria-label={props.title}
                class="relative w-[28rem] animate-rise rounded-card border border-edge bg-panel shadow-2xl"
            >
                <h2 class="heading border-b border-line px-6 py-4 text-xl">{props.title}</h2>
                <div class="flex flex-col gap-4 px-6 py-5 text-sm text-soft">{props.children}</div>
                <footer class="flex justify-end gap-3 border-t border-line px-6 py-4">{props.actions}</footer>
            </section>
        </div>
    );
}
