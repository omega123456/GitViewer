import { expect, it } from 'vitest';
import { matchesNameFilter, matchesPathFilter } from '../lib/path-filter';

it('filters paths by substring or by * and ? wildcards', () => {
  expect(matchesPathFilter('src/App.tsx', '  ')).toBe(true);
  expect(matchesPathFilter('src/App.tsx', 'c/APP')).toBe(true);
  expect(matchesPathFilter('src/App.tsx', 'lib')).toBe(false);
  expect(matchesPathFilter('src/app.ts', ' *.ts ')).toBe(true);
  expect(matchesPathFilter('src/app.tsx', '*.ts')).toBe(false);
  expect(
    matchesPathFilter(
      'tests/Unit/PropertySourceMySQLTest.php',
      'Property*Test.php',
    ),
  ).toBe(true);
  expect(matchesPathFilter('src/app.ts', 'a?p.ts')).toBe(true);
  expect(matchesPathFilter('src/ap.ts', 'a?p.ts')).toBe(false);
  expect(matchesPathFilter('src/components/App.tsx', 'components/*.tsx')).toBe(
    true,
  );
  expect(matchesPathFilter('src/app.ts', 'src/*.ts')).toBe(true);
  expect(matchesPathFilter('src/lib/app.ts', 'src/*.ts')).toBe(false);
  expect(matchesPathFilter('src/lib/app.ts', 'src/???/app.ts')).toBe(true);
  expect(matchesPathFilter('src/lib/app.ts', 'src?lib/app.ts')).toBe(false);
  expect(matchesPathFilter('src/lib/app.ts', 'lib/app.ts*')).toBe(true);
});

it('filters names by substring or by * and ? wildcards', () => {
  expect(matchesNameFilter('App.tsx', '')).toBe(true);
  expect(matchesNameFilter('App.tsx', 'PP')).toBe(true);
  expect(matchesNameFilter('App.tsx', '*.TSX')).toBe(true);
  expect(matchesNameFilter('App.tsx', 'a*')).toBe(true);
  expect(matchesNameFilter('App.tsx', 'x*')).toBe(false);
  expect(matchesNameFilter('App.tsx', 'App.ts?')).toBe(true);
});
