import { onCleanup, onMount } from 'solid-js';

type Open = { box: () => HTMLElement | undefined; close: () => void };

// Só a janela aberta por último responde ao teclado.
const stack: Open[] = [];

const reachable = (box: HTMLElement) =>
    [...box.querySelectorAll<HTMLElement>('a[href], button, input, select, textarea, [tabindex]')].filter(
        (el) => !el.matches(':disabled, [tabindex="-1"]')
    );

/** The dialog in front, if any. */
export const topModal = () => stack.at(-1);

window.addEventListener(
    'keydown',
    (event) => {
        const top = stack.at(-1);
        if (!top) return;
        if (event.key === 'Escape') {
            event.stopImmediatePropagation();
            top.close();
            return;
        }
        const box = event.key === 'Tab' && top.box();
        if (!box) return;
        const items = reachable(box);
        if (!items.length) return;
        const next = items.indexOf(document.activeElement as HTMLElement) + (event.shiftKey ? -1 : 1);
        const inside = items.includes(document.activeElement as HTMLElement);
        if (inside && next >= 0 && next < items.length) return;
        event.preventDefault();
        items.at(event.shiftKey ? -1 : 0)?.focus();
    },
    true
);

/** A modal keeps the keyboard: Escape closes it, focus moves in, Tab stays inside, focus goes back on close. */
export function useModal(box: () => HTMLElement | undefined, close: () => void) {
    const opener = document.activeElement as HTMLElement | null;
    const entry = { box, close };
    stack.push(entry);
    onMount(() => {
        const el = box();
        if (el) reachable(el)[0]?.focus();
    });
    onCleanup(() => {
        stack.splice(stack.indexOf(entry), 1);
        if (opener?.isConnected) opener.focus();
    });
}

const scrolls = new Map<string, number>();

/** Ref for a page's scrolling list: coming back to the page puts it where it was. The list can still
 * be loading, so the spot is set again as content arrives, until it is reached or the person scrolls. */
export function keepScroll(key: string) {
    return (el: HTMLElement) => {
        const want = scrolls.get(key) ?? 0;
        const grow = new MutationObserver(() => put());
        const put = () => {
            el.scrollTop = want;
            if (el.scrollTop >= want - 1) grow.disconnect();
        };
        const save = () => scrolls.set(key, el.scrollTop);
        if (want) {
            grow.observe(el, { childList: true, subtree: true });
            requestAnimationFrame(put);
        }
        el.addEventListener('scroll', save, { passive: true });
        el.addEventListener('wheel', () => grow.disconnect(), { passive: true, once: true });
        onCleanup(() => grow.disconnect());
    };
}
