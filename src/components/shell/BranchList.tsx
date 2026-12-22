import { Eraser, FolderPlus, Plus } from 'lucide-react';
import { perform } from '../../lib/query';
import { pruneBranches } from '../../lib/prune';
import type { Branch } from '../../lib/types';
import { runs } from '../../stores/activity';
import { Button } from '../shared/Button';
import { BusyIcon } from '../shared/BusyIcon';
import { quietIcon } from '../shared/styles';
import type { RetryableQuery } from '../states/Errors';
import type { BranchListContext } from './branch-rows';
import { BranchFlyoutContent } from './BranchFlyoutContent';
import { BranchRow } from './BranchRow';
import { WorktreeRow } from './WorktreeRow';

export interface BranchListProps {
  context: BranchListContext;
  query: RetryableQuery & { data?: Branch[] };
  switching: boolean;
  filter: string;
  onFilter: (filter: string) => void;
  onCreate: () => void;
  onCreateWorktree: () => void;
  onPressInside: () => void;
}
function PruneButton({
  context,
  switching,
}: {
  context: BranchListContext;
  switching: boolean;
}) {
  const checking = runs(context.activity, 'branch_gone');
  return (
    <Button
      title="Check the remote and delete local branches whose remote branch was deleted"
      aria-busy={checking}
      disabled={context.disabled || switching}
      className={`h-5 text-label ${quietIcon}`}
      onClick={() => void pruneBranches(context.repo, context.status.branch)}
    >
      <BusyIcon busy={checking} icon={Eraser} className="size-3" />
      {checking ? 'Checking remote…' : 'Prune'}
    </Button>
  );
}
function pruneAction(heading: string, props: BranchListProps) {
  if (heading !== 'Local branches') return null;
  const tracked = props.query.data?.some(
    (branch) => !branch.remote && branch.upstream,
  );
  if (!tracked) return null;
  return <PruneButton context={props.context} switching={props.switching} />;
}
function ListFooter({ props }: { props: BranchListProps }) {
  const { context } = props;
  const prunable = context.worktrees.all.some((worktree) => worktree.prunable);
  return (
    <>
      <Button
        variant="standard"
        disabled={context.disabled}
        onClick={props.onCreate}
      >
        <Plus className="size-3" />
        New branch
      </Button>
      <Button
        variant="standard"
        disabled={context.disabled}
        onClick={props.onCreateWorktree}
      >
        <FolderPlus className="size-3" />
        New worktree
      </Button>
      {prunable && (
        <Button
          disabled={context.disabled}
          onClick={() =>
            void perform('worktree_prune', { repo: context.anchor })
          }
        >
          <Eraser className="size-3" />
          Prune missing
        </Button>
      )}
    </>
  );
}
export function BranchList(props: BranchListProps) {
  const { context } = props;
  return (
    <BranchFlyoutContent
      query={props.query}
      filter={props.filter}
      onFilter={props.onFilter}
      worktrees={context.worktrees}
      onPressInside={props.onPressInside}
      renderBranch={(branch) => <BranchRow branch={branch} context={context} />}
      renderWorktree={(worktree) => (
        <WorktreeRow worktree={worktree} context={context} />
      )}
      headingAction={(heading) => pruneAction(heading, props)}
    >
      <ListFooter props={props} />
    </BranchFlyoutContent>
  );
}
