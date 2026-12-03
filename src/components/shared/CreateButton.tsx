import { createModes, type CreateMode } from '../../lib/create';
import { keysOf } from '../../lib/options';
import { Spinner } from './Spinner';
import { SplitButton, SplitMenu, SplitPrimary } from './SplitButton';
const createModeOptions = keysOf(createModes);
function PrimaryLabel({ mode, busy }: { mode: CreateMode; busy: boolean }) {
  if (!busy) return createModes[mode];
  return (
    <>
      <Spinner />
      Creating…
    </>
  );
}
export function CreateButton({
  mode,
  disabled,
  busy,
  optionsLabel,
  form,
  onMode,
}: {
  mode: CreateMode;
  disabled: boolean;
  busy: boolean;
  optionsLabel: string;
  form: string;
  onMode: (mode: CreateMode) => void;
}) {
  return (
    <SplitButton>
      <SplitPrimary
        size="regular"
        type="submit"
        form={form}
        disabled={disabled}
        aria-busy={busy}
      >
        <PrimaryLabel mode={mode} busy={busy} />
      </SplitPrimary>
      <SplitMenu
        size="regular"
        label={optionsLabel}
        disabled={disabled}
        width="w-44"
        value={mode}
        options={createModeOptions}
        onChange={onMode}
        renderOption={(option) => createModes[option]}
      />
    </SplitButton>
  );
}
