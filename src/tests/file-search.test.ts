import { createElement, type ReactNode } from 'react';
import { renderHook, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { expect, it } from 'vitest';
import { FILE_ROW_LIMIT, useWarmFileSearch } from '../lib/file-search';
import { client, connectEvents, queryKey, useFileSearch } from '../lib/query';
import { callsFor, emit, mockCommand } from './harness';
import { settings } from './fixtures';

const SUPERSEDED_THEN_ANSWERED = 2;

function queryWrapper({ children }: { children: ReactNode }) {
  return createElement(QueryClientProvider, { client: client }, children);
}

it('retries a file search only when a newer search superseded it', async () => {
  let attempts = 0;
  mockCommand('files_search', ({ query }) => {
    attempts += 1;
    if (query === 'broken') throw { category: 'refused', message: 'No index' };
    if (attempts === 1)
      throw { category: 'superseded', message: 'A newer search replaced it' };
    return { matches: [{ path: 'a.ts', positions: [0] }], total: 1 };
  });
  const args = { repo: 'search', query: 'a', ignored: false };
  const { result, rerender } = renderHook(
    ({ query }) => useFileSearch({ ...args, query: query }, true),
    { wrapper: queryWrapper, initialProps: { query: 'a' } },
  );
  await waitFor(() => expect(result.current.data?.total).toBe(1));
  expect(attempts).toBe(SUPERSEDED_THEN_ANSWERED);
  rerender({ query: 'broken' });
  await waitFor(() => expect(result.current.isError).toBe(true));
  expect(attempts).toBe(SUPERSEDED_THEN_ANSWERED + 1);
});

it('refreshes only file searches when a new file index is ready', async () => {
  const search = queryKey('files_search', {
    repo: 'one',
    query: '',
    ignored: true,
  });
  const others = [
    queryKey('tree', { repo: 'one', path: '' }),
    queryKey('status', { repo: 'one' }),
    queryKey('files_search', { repo: 'two', query: '', ignored: true }),
  ];
  for (const key of [search, ...others]) client.setQueryData(key, []);
  const stop = await connectEvents();
  emit('repo://files-indexed', { repo: 'one' });
  expect(client.getQueryState(search)?.isInvalidated).toBe(true);
  for (const key of others)
    expect(client.getQueryState(key)?.isInvalidated).toBe(false);
  stop();
});

it('builds the file index once for each repository that is shown', async () => {
  client.setQueryData(queryKey('settings_get', {}), {
    ...settings,
    searchIgnoredFiles: true,
  });
  mockCommand('files_search', () => ({ matches: [], total: 0 }));
  const warmed = (repo: string) => ({
    repo: repo,
    query: '',
    ignored: true,
    limit: FILE_ROW_LIMIT,
  });
  const { rerender } = renderHook(({ repo }) => useWarmFileSearch(repo), {
    wrapper: queryWrapper,
    initialProps: { repo: '' },
  });
  expect(callsFor('files_search')).toHaveLength(0);
  for (const repo of ['one', 'two']) {
    rerender({ repo: repo });
    await waitFor(() =>
      expect(
        client.getQueryData(queryKey('files_search', warmed(repo))),
      ).toBeDefined(),
    );
  }
  rerender({ repo: 'one' });
  expect(callsFor('files_search')).toEqual([warmed('one'), warmed('two')]);
});
