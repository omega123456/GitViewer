import { expect, it } from 'vitest';
import { stackEntries } from '../components/diff/stack-entries';
import { changeNodes, opensFile, treeRoot } from '../components/sidebar/nodes';
import type { Entry } from '../lib/types';
import { status } from './fixtures';

const generatedFolder: Entry = {
  kind: 'untracked',
  path: 'generated',
  index: '?',
  worktree: '?',
  folder: true,
};

it('shows a collapsed untracked folder as a leaf that opens no file', () => {
  const entries = [...status.entries, generatedFolder];
  const nodes = changeNodes(entries, 'unstaged', '');
  expect(nodes[treeRoot].children).toContain('generated');
  expect(nodes.generated.directory).toBe(false);
  expect(nodes.generated.folder).toBe(true);
  expect(opensFile(nodes.generated)).toBe(false);
  expect(opensFile(nodes['new.txt'])).toBe(true);
  expect(opensFile(nodes.src)).toBe(false);
});

it('leaves collapsed untracked folders out of the all changes stack', () => {
  const entries = stackEntries({
    stack: 'unstaged',
    commit: undefined,
    commitStatuses: {},
    compared: undefined,
    status: { ...status, entries: [...status.entries, generatedFolder] },
    filter: '',
  });
  const paths = entries.map((entry) => entry.selection.path);
  expect(paths).toContain('new.txt');
  expect(paths).not.toContain('generated');
});
