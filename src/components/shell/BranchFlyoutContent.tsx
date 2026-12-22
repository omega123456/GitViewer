import type { ReactNode } from 'react';
import { Popover } from 'radix-ui';
import { Search } from 'lucide-react';
import type { Branch, Worktree } from '../../lib/types';
import { TextInput } from '../shared/TextInput';
import { VirtualList } from '../shared/VirtualList';
import {
  dynamic,
  flyout,
  mutedLabel,
  searchBox,
  searchInput,
} from '../shared/styles';
import { ErrorRetry, type RetryableQuery } from '../states/Errors';
import {
  filteredBranches,
  listRows,
  longestLabel,
  shownWorktrees,
  type BranchListRow,
  type WorktreeSet,
} from './branch-rows';

const BRANCH_ROW_HEIGHT = 30;

interface BranchFlyoutProps {
  label?: string;
  query: RetryableQuery & { data?: Branch[] };
  filter: string;
  onFilter: (filter: string) => void;
  worktrees?: WorktreeSet;
  renderBranch: (branch: Branch) => ReactNode;
  renderWorktree?: (worktree: Worktree) => ReactNode;
  headingAction?: (heading: string) => ReactNode;
  onPressInside?: () => void;
  children: ReactNode;
}

function FilterField({ filter, onFilter, worktrees }: BranchFlyoutProps) {
  const label = worktrees?.linked
    ? 'Filter worktrees and branches'
    : 'Filter branches';
  return (
    <label className={`mb-2 h-7 shrink-0 ${searchBox}`}>
      <Search className="size-3.5 shrink-0 text-muted dark:text-muted-dark" />
      <TextInput
        aria-label={label}
        className={searchInput}
        placeholder={label}
        value={filter}
        onChange={(event) => onFilter(event.target.value)}
      />
    </label>
  );
}

function ListRow({
  row,
  props,
}: {
  row: BranchListRow;
  props: BranchFlyoutProps;
}) {
  if (row.kind === 'branch') return props.renderBranch(row.branch);
  if (row.kind === 'worktree') return props.renderWorktree?.(row.worktree);
  return (
    <div className="flex h-group items-center gap-2 px-2">
      <h3 className={`flex-1 font-semibold ${mutedLabel}`}>{row.heading}</h3>
      {props.headingAction?.(row.heading)}
    </div>
  );
}

export function BranchFlyoutContent(props: BranchFlyoutProps) {
  const { query, filter, worktrees } = props;
  const branches = query.data ?? [];
  const shown = worktrees ? shownWorktrees(worktrees, filter) : [];
  const rows = listRows(shown, filteredBranches(branches, filter));
  const longest = longestLabel(branches, worktrees?.all ?? []);
  return (
    <Popover.Content
      aria-label={props.label}
      onPointerDownCapture={props.onPressInside}
      align="start"
      style={dynamic({ '--branches-name-width': `${longest}ch` })}
      className={`z-30 flex h-96 max-h-(--radix-popover-content-available-height) w-branches max-w-(--radix-popover-content-available-width) flex-col p-2 ${flyout}`}
    >
      <FilterField {...props} />
      <ErrorRetry label="Could not load branches" query={query} />
      <VirtualList
        label="Branches"
        items={rows}
        height={BRANCH_ROW_HEIGHT}
        render={(row) => <ListRow row={row} props={props} />}
      />
      <div className="mt-2 flex shrink-0 flex-wrap gap-1.5 border-t border-line pt-2 dark:border-line-dark">
        {props.children}
      </div>
    </Popover.Content>
  );
}
