// Neighbour choice with real screen layouts (1280x800). Run: node --test scripts/spatial.test.mjs
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { nearest } from '../src/lib/spatial.ts';

const box = (name, left, top, width, height) => ({ name, left, top, right: left + width, bottom: top + height });
const go = (screen, from, direction) => {
    const others = screen.filter((b) => b.name !== from);
    return others[
        nearest(
            screen.find((b) => b.name === from),
            others,
            direction
        )
    ]?.name ?? null;
};

const nav = ['ranking', 'mods', 'servers', 'settings'].map((n, i) => box(n, 20, 100 + i * 50, 200, 44));

test('sidebar: up and down walk it, right enters the page, the ends stop', () => {
    const screen = [...nav, box('row1', 272, 190, 976, 56), box('row2', 272, 252, 976, 56), box('tab', 272, 130, 120, 32)];
    assert.equal(go(screen, 'ranking', 'down'), 'mods');
    assert.equal(go(screen, 'mods', 'up'), 'ranking');
    assert.equal(go(screen, 'mods', 'right'), 'tab');
    assert.equal(go(screen, 'servers', 'right'), 'row1');
    assert.equal(go(screen, 'ranking', 'up'), null);
    assert.equal(go(screen, 'ranking', 'left'), null);
});

test('ranking list: rows walk down, tabs walk sideways, left goes to the sidebar', () => {
    const screen = [
        ...nav,
        box('all', 272, 130, 90, 32),
        box('mine', 366, 130, 140, 32),
        box('refresh', 1128, 130, 120, 32),
        box('row1', 272, 190, 976, 56),
        box('row2', 272, 252, 976, 56),
        box('row3', 272, 314, 976, 56)
    ];
    assert.equal(go(screen, 'row1', 'down'), 'row2');
    assert.equal(go(screen, 'row3', 'up'), 'row2');
    assert.equal(go(screen, 'all', 'right'), 'mine');
    assert.equal(go(screen, 'mine', 'right'), 'refresh');
    assert.equal(go(screen, 'refresh', 'down'), 'row1');
    assert.equal(go(screen, 'row1', 'left'), 'servers');
    assert.equal(go(screen, 'row1', 'right'), null);
});

test('card grid: moves by column and row; a short last row is still reached', () => {
    const card = (name, col, row) => box(name, 272 + col * 330, 190 + row * 190, 316, 176);
    const screen = [...nav, card('a', 0, 0), card('b', 1, 0), card('c', 2, 0), card('d', 0, 1), card('e', 1, 1), card('f', 0, 2)];
    assert.equal(go(screen, 'a', 'right'), 'b');
    assert.equal(go(screen, 'b', 'down'), 'e');
    assert.equal(go(screen, 'c', 'down'), 'e');
    assert.equal(go(screen, 'e', 'down'), 'f');
    assert.equal(go(screen, 'e', 'left'), 'd');
    assert.equal(go(screen, 'c', 'left'), 'b');
});

test('dialog: the two footer buttons and the field above them', () => {
    const screen = [box('field', 440, 300, 400, 36), box('cancel', 640, 440, 100, 36), box('ok', 752, 440, 100, 36)];
    assert.equal(go(screen, 'field', 'down'), 'cancel');
    assert.equal(go(screen, 'cancel', 'right'), 'ok');
    assert.equal(go(screen, 'ok', 'left'), 'cancel');
    assert.equal(go(screen, 'ok', 'up'), 'field');
    assert.equal(go(screen, 'ok', 'down'), null);
});
