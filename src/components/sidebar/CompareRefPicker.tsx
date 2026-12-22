import { useId, useState, type ComponentProps } from 'react';
import { ChevronDown } from 'lucide-react';
import { Popover } from 'radix-ui';
import { Button } from '../shared/Button';
import { mutedLabel, pill, selectedRow, treeChevron } from '../shared/styles';
import { BranchFlyoutContent } from '../shell/BranchFlyoutContent';

interface CompareRefPickerProps {
  id?: string;
  label: string;
  value: string;
  invalid: boolean;
  query: ComponentProps<typeof BranchFlyoutContent>['query'];
  onSelect: (reference: string) => void;
}

function RefOption({
  name,
  selected,
  onSelect,
}: {
  name: string;
  selected: boolean;
  onSelect: (reference: string) => void;
}) {
  return (
    <Button
      aria-pressed={selected}
      title={name}
      className={`relative h-section w-full justify-start px-3 ${selected ? selectedRow : ''}`}
      onClick={() => onSelect(name)}
    >
      {selected && <span className={pill} />}
      <span className="truncate font-mono">{name}</span>
    </Button>
  );
}

function RefTrigger({
  id,
  label,
  value,
  invalid,
}: Pick<CompareRefPickerProps, 'id' | 'label' | 'value' | 'invalid'>) {
  const valueId = useId();
  return (
    <div className="flex flex-col gap-0.5">
      <span className={`font-semibold ${mutedLabel}`}>{label}</span>
      <Popover.Trigger asChild>
        <Button
          id={id}
          variant="standard"
          aria-label={label}
          aria-describedby={valueId}
          aria-invalid={invalid}
          title={value}
          className="h-7 w-full aria-invalid:border-b-error-ink aria-invalid:shadow-underline-error dark:aria-invalid:border-b-error-ink-dark dark:aria-invalid:shadow-underline-error"
        >
          <span
            id={valueId}
            className="min-w-0 flex-1 truncate text-left font-mono text-diff"
          >
            {value}
          </span>
          <ChevronDown className={treeChevron} />
        </Button>
      </Popover.Trigger>
    </div>
  );
}

export function CompareRefPicker(props: CompareRefPickerProps) {
  const { label, value, query, onSelect } = props;
  const [search, setSearch] = useState<string | null>(null);
  const filter = search ?? '';
  const typedReference = filter.trim();
  const choose = (reference: string) => {
    onSelect(reference);
    setSearch(null);
  };
  return (
    <Popover.Root
      open={search !== null}
      onOpenChange={(open) => setSearch(open ? '' : null)}
    >
      <RefTrigger {...props} />
      <Popover.Portal>
        <BranchFlyoutContent
          label={`Choose ${label.toLowerCase()} reference`}
          query={query}
          filter={filter}
          onFilter={setSearch}
          renderBranch={(branch) => (
            <RefOption
              name={branch.name}
              selected={branch.name === value}
              onSelect={choose}
            />
          )}
        >
          <Button
            variant="standard"
            disabled={!typedReference}
            onClick={() => choose(typedReference)}
          >
            Use typed reference
          </Button>
          <Button onClick={() => choose('')}>Reset to default</Button>
        </BranchFlyoutContent>
      </Popover.Portal>
    </Popover.Root>
  );
}
