/** Which neighbour a direction goes to, from screen rectangles only (no DOM here: it is tested on its own). */
export type Direction = 'up' | 'down' | 'left' | 'right';
export type Box = { left: number; top: number; right: number; bottom: number };

/** Index of the candidate closest to `from` in that direction, or -1. A candidate counts when it starts
 * past the middle of `from`, in line with it or past its edge. Being off to the side weighs double the distance ahead. */
export function nearest(from: Box, candidates: Box[], direction: Direction): number {
    const vertical = direction === 'up' || direction === 'down';
    const forward = direction === 'down' || direction === 'right' ? 1 : -1;
    // Along the direction and across it, mirrored so that "ahead" always grows.
    const axes = (b: Box) => {
        const [a, z] = vertical ? [b.top, b.bottom] : [b.left, b.right];
        const [c, d] = vertical ? [b.left, b.right] : [b.top, b.bottom];
        return { near: forward > 0 ? a : -z, far: forward > 0 ? z : -a, c, d };
    };
    const here = axes(from);
    const middle = (here.near + here.far) / 2;
    let best = -1;
    let score = Number.POSITIVE_INFINITY;
    candidates.forEach((box, i) => {
        const there = axes(box);
        if (there.near < middle - 1) return;
        const ahead = Math.max(0, there.near - here.far);
        const aside = Math.max(0, there.c - here.d, here.c - there.d);
        // Diagonal and not past the edge (a header button, seen from a wide row) is no neighbour.
        if (aside > 0 && there.near < here.far - 1) return;
        const off = Math.abs((there.c + there.d) / 2 - (here.c + here.d) / 2);
        const value = ahead + aside * 2 + off * 0.1;
        if (value < score) {
            score = value;
            best = i;
        }
    });
    return best;
}
