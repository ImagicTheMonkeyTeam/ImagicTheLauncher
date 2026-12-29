/** The whole interface with a game controller (Gamepad API, standard layout). */
import { createSignal } from 'solid-js';
import { topModal } from '@/lib/hooks';
import { type Direction, nearest } from '@/lib/spatial';

/** True from a controller press until the mouse or the keyboard is used again. */
export const [padInUse, setPadInUse] = createSignal(false);
/** The screen in front has a search field (the hint for it shows only then). */
export const [padSearch, setPadSearch] = createSignal(false);

type Options = {
    /** False leaves every press alone: the window is behind, or the controller belongs to a game. */
    active: () => boolean;
    back: () => void;
    turnPage: (step: 1 | -1) => void;
};

const BUTTONS = {
    0: 'a',
    1: 'b',
    3: 'y',
    4: 'lb',
    5: 'rb',
    6: 'lt',
    7: 'rt',
    12: 'up',
    13: 'down',
    14: 'left',
    15: 'right'
};
type Press = (typeof BUTTONS)[keyof typeof BUTTONS];

const REPEATS: Press[] = ['up', 'down', 'left', 'right', 'lt', 'rt'];
const DELAY = 400;
const EVERY = 120;
const DEAD_ZONE = 0.5;
const FOCUSABLE = 'a[href], button, input, select, textarea, summary, [tabindex]';

let last: DOMRect | null = null;

const pads = () => [...navigator.getGamepads()].filter((p): p is Gamepad => !!p?.connected);

function pressed(list: Gamepad[]) {
    const held = new Set<Press>();
    for (const pad of list) {
        for (const [index, name] of Object.entries(BUTTONS)) if (pad.buttons[Number(index)]?.pressed) held.add(name);
        const [x = 0, y = 0] = pad.axes;
        // The stick gives one direction: the axis pushed further.
        if (Math.max(Math.abs(x), Math.abs(y)) > DEAD_ZONE)
            held.add(Math.abs(x) > Math.abs(y) ? (x > 0 ? 'right' : 'left') : y > 0 ? 'down' : 'up');
    }
    return held;
}

/** The open dialog, or the whole window. */
const scope = () => topModal()?.box() ?? document.body;

const items = () =>
    [...scope().querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
        (el) =>
            !el.matches(':disabled, [tabindex="-1"]') &&
            !el.closest('[data-nopad], [inert]') &&
            el.checkVisibility({ visibilityProperty: true })
    );

const scrollable = (el: Element) =>
    el.scrollHeight > el.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(el).overflowY);

function scroller(el: Element | null) {
    for (let at = el?.parentElement; at; at = at.parentElement) if (scrollable(at)) return at;
    return null;
}

const inView = (el: Element, box: Element) => {
    const [a, b] = [el.getBoundingClientRect(), box.getBoundingClientRect()];
    return a.bottom > b.top && a.top < b.bottom;
};

/** Rows scrolled out of a list count only for someone already inside that list. */
function reachable(el: HTMLElement, from: HTMLElement) {
    const box = scroller(el);
    return !box || box.contains(from) || inView(el, box);
}

let lastInPage = false;
const inPage = (el: Element) => !!el.closest('main');

function remember(el: HTMLElement) {
    last = el.getBoundingClientRect();
    lastInPage = inPage(el);
}

function focus(el: HTMLElement | undefined | null) {
    if (!el) return;
    el.focus({ preventScroll: true });
    el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    remember(el);
}

/** Where to start when nothing is focused: near what was focused before it left the screen (page stays
 * in the page, sidebar in the sidebar), else the current page in the sidebar. */
function entry(list: HTMLElement[]) {
    if (!last) return list.find((el) => el.getAttribute('aria-current') === 'page') ?? list[0];
    const far = (el: HTMLElement) => {
        const box = el.getBoundingClientRect();
        return Math.hypot(box.x - (last?.x ?? 0), box.y - (last?.y ?? 0)) + (inPage(el) === lastInPage ? 0 : 1e6);
    };
    return [...list].sort((a, b) => far(a) - far(b))[0];
}

const current = (list: HTMLElement[]) => list.find((el) => el === document.activeElement);

function change(el: HTMLSelectElement | HTMLInputElement) {
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
}

function move(direction: Direction) {
    const list = items();
    const from = current(list);
    if (!from) return focus(entry(list));
    const sideways = direction === 'left' || direction === 'right';
    const forward = direction === 'right' || direction === 'down';
    if (sideways && from instanceof HTMLInputElement && from.type === 'range') {
        forward ? from.stepUp() : from.stepDown();
        return change(from);
    }
    const others = list.filter((el) => el !== from && reachable(el, from));
    const pick = (among: HTMLElement[]) =>
        among[
            nearest(
                from.getBoundingClientRect(),
                among.map((el) => el.getBoundingClientRect()),
                direction
            )
        ];
    if (sideways) return focus(pick(others));
    // Up and down stay in the list while it has somewhere to go, then leave it: focus is never stuck.
    const box = scroller(from);
    // Left behind by the triggers: the focus comes to what is on screen.
    if (box && !inView(from, box)) return focus(others.find((el) => box.contains(el) && inView(el, box)));
    const inside = box && pick(others.filter((el) => box.contains(el)));
    if (inside) return focus(inside);
    if (box && (forward ? box.scrollTop + box.clientHeight < box.scrollHeight - 1 : box.scrollTop > 0))
        return box.scrollBy({ top: forward ? 96 : -96 });
    // Only left and right cross between the sidebar and the page.
    const next = pick(others.filter((el) => inPage(el) === inPage(from)));
    // A dialog with a long text has nothing to focus beside it: the arrows still read it.
    next ? focus(next) : scroll(forward ? 1 : -1);
}

function activate() {
    const list = items();
    const el = current(list);
    if (!el) return focus(entry(list));
    if (el instanceof HTMLSelectElement) {
        el.selectedIndex = (el.selectedIndex + 1) % el.options.length;
        return change(el);
    }
    remember(el);
    el.click();
}

function scroll(step: 1 | -1) {
    const area = [...scope().querySelectorAll('*')]
        .filter(scrollable)
        .sort((a, b) => b.clientHeight - a.clientHeight)[0];
    const box = scroller(document.activeElement) ?? area;
    box?.scrollBy({ top: step * box.clientHeight * 0.3 });
}

function act(press: Press, options: Options) {
    setPadInUse(true);
    document.documentElement.dataset.pad = '';
    const modal = topModal();
    if (press === 'up' || press === 'down' || press === 'left' || press === 'right') move(press);
    else if (press === 'a') activate();
    else if (press === 'b') modal ? modal.close() : options.back();
    else if (press === 'lt') scroll(-1);
    else if (press === 'rt') scroll(1);
    else if (press === 'y') focus(scope().querySelector<HTMLElement>('input[type="search"]'));
    else if (!modal) {
        options.turnPage(press === 'rb' ? 1 : -1);
        last = null;
        focus(scope().querySelector<HTMLElement>('[aria-current="page"]'));
    }
    setPadSearch(!!scope().querySelector('input[type="search"]'));
}

const rest = () => {
    setPadInUse(false);
    delete document.documentElement.dataset.pad;
};

/** Returns the function that turns it off. Nothing runs while no controller is connected. */
export function startGamepad(options: Options) {
    let frame = 0;
    let before = new Set<Press>();
    let seen = 0;
    const due = new Map<Press, number>();

    const tick = (now: number) => {
        const list = pads();
        if (!list.length) {
            frame = 0;
            return rest();
        }
        frame = requestAnimationFrame(tick);
        const held = pressed(list);
        // After a pause (window hidden) or while off, what is held is not a new press.
        const fresh = options.active() && now - seen < 500;
        seen = now;
        if (!fresh) due.clear();
        for (const press of fresh ? held : []) {
            const at = due.get(press);
            if (!before.has(press)) {
                due.set(press, now + DELAY);
                act(press, options);
            } else if (at !== undefined && now >= at && REPEATS.includes(press)) {
                due.set(press, now + EVERY);
                act(press, options);
            }
        }
        before = held;
    };
    const wake = () => {
        if (frame || !pads().length) return;
        before = new Set();
        seen = performance.now();
        frame = requestAnimationFrame(tick);
    };
    const mouse = (event: MouseEvent) => (event.movementX || event.movementY) && rest();
    const others = ['mousedown', 'keydown', 'wheel'] as const;

    window.addEventListener('gamepadconnected', wake);
    window.addEventListener('mousemove', mouse);
    for (const name of others) window.addEventListener(name, rest, { capture: true, passive: true });
    wake();

    return () => {
        cancelAnimationFrame(frame);
        rest();
        window.removeEventListener('gamepadconnected', wake);
        window.removeEventListener('mousemove', mouse);
        for (const name of others) window.removeEventListener(name, rest, { capture: true });
    };
}
