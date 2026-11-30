import { test } from 'node:test';
import assert from 'node:assert/strict';
import { agrees, bands, compile, crossing, direction } from './model.ts';

test('compile follows precedence, unary minus, power and functions', () => {
  const f = compile('(price - cost) * x - rent', ['price', 'cost', 'x', 'rent']);
  assert.equal(f({ price: 3, cost: 1, x: 100, rent: 150 }), 50);
  assert.equal(compile('-2 ^ 2 + 2 * 3', [])({}), -4 + 6);
  assert.equal(compile('2 ^ 3 ^ 2', [])({}), 512);
  assert.equal(compile('max(a, 1.5e1) + round(.4) - abs(-1) + sqrt(9)', ['a'])({ a: 2 }), 17);
});
test('compile rejects code, unknown names and broken syntax', () => {
  for (const bad of ['alert(1)', 'a.constructor', 'window', '1 +', '(1', '1 2', 'min', 'a; b'])
    assert.throws(() => compile(bad, ['a', 'b']), bad);
});
test('crossing finds the first sign change, interpolated', () => {
  assert.equal(crossing([-100, -50, 50, 100]), 1.5);
  assert.equal(crossing([0, 10, 20], [5, 5, 5]), 0.5);
  assert.equal(crossing([1, 2, 3]), null);
  assert.equal(crossing([-1, 0]), 1);
});
test('direction treats tiny changes as the same', () => {
  assert.equal(direction(1000, 1004), 'same');
  assert.equal(direction(1000, 1100), 'up');
  assert.equal(direction(0, -2), 'down');
});
test('agrees catches a formula that does not match its own chart', () => {
  const rev = compile('price * x', ['price', 'x']);
  assert.equal(agrees(['0', '1,000', '2,000'], [[0, 3000, 6000]], [rev], { price: 3 }, 'x'), true);
  assert.equal(agrees(['0', '1,000', '2,000'], [[0, 3000, 6000]], [rev], { price: 0.25 }, 'x'), false);
  assert.equal(agrees(['Jan', 'Feb'], [[1, 2]], [rev], { price: 3 }, 'x'), false);
  assert.equal(agrees(['0', '1'], [[0, 3], [1, 1]], [rev], { price: 3 }, 'x'), false);
});
test('bands split at the crossing and mark which side is above', () => {
  const b = bands([0, 1, 2], [0, 2, 4], [1, 1, 1]);
  assert.deepEqual(b.map(x => x.pos), [false, true]);
  assert.deepEqual(b[0].pts, [[0, 0], [0.5, 1], [0.5, 1], [0, 1]]);
  assert.deepEqual(b[1].pts[0], [0.5, 1]);
  assert.equal(bands([0, 1], [2, 3], [1, 1]).length, 1);
});
