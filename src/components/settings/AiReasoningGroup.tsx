import { useState } from 'react';
import { Brain, Gauge } from 'lucide-react';
import type { ReasoningEffort } from '../../lib/types';
import { Select } from '../shared/Select';
import { TextInput } from '../shared/TextInput';
import { field } from '../shared/styles';
import { FieldError } from '../states/Errors';
import { SettingCard, SettingGroup } from './SettingCard';

export const MIN_REASONING_BUDGET = 1024;
export const MAX_REASONING_BUDGET = 131072;
const WHOLE_NUMBER = /^\d+$/;
const reasoningEfforts: ReasoningEffort[] = [
  'none',
  'low',
  'medium',
  'high',
  'xhigh',
];
const reasoningEffortLabels: Record<ReasoningEffort, string> = {
  none: 'None',
  low: 'Low',
  medium: 'Medium',
  high: 'High',
  xhigh: 'Extra high',
};

export type BudgetDraft =
  { valid: true; tokens: number | null } | { valid: false; message: string };

export function formatReasoningBudget(tokens: number | null): string {
  return tokens === null ? '' : String(tokens);
}

export function parseReasoningBudget(draft: string): BudgetDraft {
  const trimmed = draft.trim();
  if (!trimmed) return { valid: true, tokens: null };
  if (!WHOLE_NUMBER.test(trimmed))
    return { valid: false, message: 'Enter a whole number of tokens.' };
  const tokens = Number(trimmed);
  if (tokens < MIN_REASONING_BUDGET || tokens > MAX_REASONING_BUDGET)
    return {
      valid: false,
      message: `Enter a value between ${MIN_REASONING_BUDGET.toLocaleString()} and ${MAX_REASONING_BUDGET.toLocaleString()} tokens, or leave empty.`,
    };
  return { valid: true, tokens: tokens };
}

export function useBudgetDraft(initial: number | null) {
  const [draft, setDraft] = useState(() => formatReasoningBudget(initial));
  const [error, setError] = useState<string | null>(null);
  const change = (value: string) => {
    setDraft(value);
    setError(null);
  };
  const resolve = (fallback: number | null) => {
    const parsed = parseReasoningBudget(draft);
    return parsed.valid ? parsed.tokens : fallback;
  };
  const validate = () => {
    const parsed = parseReasoningBudget(draft);
    if (!parsed.valid) {
      setError(parsed.message);
      return null;
    }
    setError(null);
    setDraft(formatReasoningBudget(parsed.tokens));
    return parsed;
  };
  return {
    draft: draft,
    error: error,
    change: change,
    resolve: resolve,
    validate: validate,
  };
}

export function AiReasoningGroup({
  effort,
  budgetDraft,
  budgetError,
  onEffortChange,
  onBudgetChange,
  onBudgetCommit,
}: {
  effort: ReasoningEffort;
  budgetDraft: string;
  budgetError: string | null;
  onEffortChange: (effort: ReasoningEffort) => void;
  onBudgetChange: (value: string) => void;
  onBudgetCommit: () => void;
}) {
  return (
    <SettingGroup title="Reasoning">
      <SettingCard
        icon={<Brain className="size-4" />}
        title="Reasoning effort"
        description="How much the model thinks before writing the message. Higher is slower."
      >
        <span className="block w-50">
          <Select
            label="Reasoning effort"
            placeholder="Low"
            value={effort}
            options={reasoningEfforts}
            labels={reasoningEffortLabels}
            onChange={onEffortChange}
          />
        </span>
      </SettingCard>
      <SettingCard
        icon={<Gauge className="size-4" />}
        title="Reasoning budget"
        description="Leave empty for each level's default, or enter a token cap."
        below={budgetError ? <FieldError>{budgetError}</FieldError> : null}
      >
        <span className="block w-50">
          <TextInput
            aria-label="Reasoning budget"
            inputMode="numeric"
            placeholder="Level default"
            value={budgetDraft}
            className={`${field} h-8 font-mono text-diff`}
            onChange={(event) => onBudgetChange(event.target.value)}
            onBlur={onBudgetCommit}
          />
        </span>
      </SettingCard>
    </SettingGroup>
  );
}
