import type { TreeInstance } from '@headless-tree/core';
import { ChevronsDownUp, ChevronsUpDown } from 'lucide-react';
import { Button } from '../shared/Button';
import { iconButton, quietIcon } from '../shared/styles';
import { treeRoot, type Node } from './nodes';
export function TreeFolds({
  title,
  tree,
}: {
  title: string;
  tree: TreeInstance<Node>;
}) {
  return (
    <>
      <Button
        variant="icon"
        className={`${iconButton} ${quietIcon}`}
        aria-label={`Expand all ${title}`}
        title={`Expand all ${title}`}
        onClick={() => void tree.expandAll()}
      >
        <ChevronsUpDown className="size-4" />
      </Button>
      <Button
        variant="icon"
        className={`${iconButton} ${quietIcon}`}
        aria-label={`Collapse all ${title}`}
        title={`Collapse all ${title}`}
        onClick={() => tree.collapseAll()}
      >
        <ChevronsDownUp className="size-4" />
      </Button>
    </>
  );
}
export function hasDirectories(nodes: Record<string, Node>) {
  return Object.keys(nodes).some(
    (id) => id !== treeRoot && nodes[id].directory,
  );
}
