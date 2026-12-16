import { act, fireEvent, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it } from 'vitest';
import { registeredActions } from '../lib/actions';
import { usePalette } from '../stores/palette';
import { useTabs } from '../stores/tabs';
import { sourceNotice } from '../components/sidebar/CommitFooter';
import type { SettingsResponse } from '../lib/types';
import {
  calls,
  callsFor,
  emit,
  emptyRepoMocks,
  mockCommand,
  pendingActivity,
} from './harness';
import {
  COMMIT_HASH,
  ai,
  generated,
  repository,
  settings,
  status,
} from './fixtures';
import { mountApp, runAction } from './workbench';

const endpoint = 'https://api.example.com/v1';
const configured: SettingsResponse = {
  ...settings,
  keyStored: true,
  ai: { ...ai, baseUrl: endpoint, model: 'gpt-4o-mini' },
};

function setup(preferences: SettingsResponse) {
  let current = preferences;
  emptyRepoMocks();
  mockCommand('settings_get', () => current);
  mockCommand('settings_set', (next) => {
    current = { ...next, keyStored: current.keyStored };
    emit('settings://changed', null);
    return next;
  });
  mockCommand('status', () => status);
  mockCommand('commit', () => COMMIT_HASH);
  useTabs.getState().open(repository.id, repository.name);
}

async function openAiPane(user: ReturnType<typeof userEvent.setup>) {
  await screen.findByLabelText('Commit message');
  await user.click(screen.getByTitle('Settings'));
  await user.click(screen.getByRole('button', { name: 'AI' }));
}

it('stores a key, reveals the draft on request, and reports a write failure', async () => {
  setup({ ...settings, ai: { ...ai } });
  const user = userEvent.setup();
  mountApp();
  await openAiPane(user);
  expect(screen.getByText('Not configured')).toBeVisible();
  expect(screen.getByText('Enter an endpoint to load the list.')).toBeVisible();
  expect(screen.getByLabelText('Model')).toBeDisabled();
  const key = screen.getByLabelText('API key');
  await user.type(key, 'secret-key');
  expect(key).toHaveAttribute('type', 'password');
  const reveal = screen.getByRole('button', { name: 'Show API key' });
  await user.click(reveal);
  expect(reveal).toHaveAttribute('aria-pressed', 'true');
  expect(key).toHaveAttribute('type', 'text');
  await user.click(screen.getByRole('button', { name: 'Save key' }));
  expect(calls).toContainEqual({
    command: 'ai_key_set',
    args: { key: 'secret-key' },
  });
  mockCommand('ai_key_set', () => {
    throw { category: 'refused', message: 'Keychain refused the write' };
  });
  await user.type(screen.getByLabelText('API key'), 'again');
  await user.click(screen.getByRole('button', { name: 'Save key' }));
  expect(await screen.findByRole('alert')).toHaveTextContent(
    'Keychain refused the write',
  );
});

it('replaces and clears a stored key without ever showing it', async () => {
  setup(configured);
  mockCommand('ai_models', () => ['gpt-4o-mini']);
  const user = userEvent.setup();
  mountApp();
  await openAiPane(user);
  expect(screen.queryByLabelText('API key')).not.toBeInTheDocument();
  expect(screen.getByText('A key is stored')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Replace' }));
  expect(screen.getByLabelText('API key')).toHaveValue('');
  await user.click(screen.getByRole('button', { name: 'Cancel' }));
  await user.click(screen.getByRole('button', { name: 'Clear' }));
  await user.click(screen.getByRole('button', { name: 'Keep key' }));
  expect(screen.getByText('A key is stored')).toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Clear' }));
  await user.click(screen.getByRole('button', { name: 'Remove' }));
  expect(calls).toContainEqual({ command: 'ai_key_set', args: { key: '' } });
});

it('tests the endpoint, lists its models, and saves the chosen one', async () => {
  setup(configured);
  mockCommand('ai_models', () => ['gpt-4o-mini', 'gpt-4o']);
  const user = userEvent.setup();
  mountApp();
  await openAiPane(user);
  expect(screen.getByText('Configured, not tested')).toBeVisible();
  await user.click(screen.getByRole('button', { name: 'Test connection' }));
  expect(await screen.findByText('Connected')).toBeVisible();
  expect(
    screen.getByText(
      '2 models available. The Generate button shows in the commit box.',
    ),
  ).toHaveAttribute('role', 'status');
  await user.click(screen.getByLabelText('Model'));
  await user.click(await screen.findByRole('option', { name: 'gpt-4o' }));
  await waitFor(() =>
    expect(calls).toContainEqual({
      command: 'settings_set',
      args: { ...configured, ai: { ...configured.ai, model: 'gpt-4o' } },
    }),
  );
  await user.clear(screen.getByRole('textbox', { name: 'Prompt' }));
  await user.type(
    screen.getByRole('textbox', { name: 'Prompt' }),
    'Summarize.',
  );
  const savedPrompt = () =>
    callsFor('settings_set').some((args) => args.ai.prompt === 'Summarize.');
  expect(savedPrompt()).toBe(false);
  await user.tab();
  await waitFor(() => expect(savedPrompt()).toBe(true));
});

it('keeps an endpoint typed right before the dialog closes', async () => {
  setup({ ...settings, ai: { ...ai } });
  const user = userEvent.setup();
  mountApp();
  await openAiPane(user);
  await user.type(screen.getByLabelText('Endpoint'), endpoint);
  await user.keyboard('{Escape}');
  await waitFor(() =>
    expect(
      callsFor('settings_set').some((args) => args.ai.baseUrl === endpoint),
    ).toBe(true),
  );
});

it('says plainly when the endpoint serves no model list, and reports a failed test', async () => {
  setup(configured);
  mockCommand('ai_models', () => []);
  const user = userEvent.setup();
  mountApp();
  await openAiPane(user);
  expect(
    await screen.findByText(
      'This endpoint does not list models. Use one that does.',
    ),
  ).toBeVisible();
  await user.click(screen.getByRole('button', { name: 'Test connection' }));
  expect(
    await screen.findByText('Connected, but this endpoint lists no models.'),
  ).toBeVisible();
  mockCommand('ai_models', () => {
    throw { category: 'network', message: 'The endpoint is unreachable.' };
  });
  await user.click(screen.getByRole('button', { name: 'Test connection' }));
  expect(await screen.findByText('Connection failed')).toBeVisible();
  expect(screen.getByText('The endpoint is unreachable.')).toBeVisible();
});

it('hides the control until the feature is fully configured', async () => {
  setup(settings);
  mountApp();
  await screen.findByLabelText('Commit message');
  expect(
    screen.queryByRole('button', { name: 'Generate' }),
  ).not.toBeInTheDocument();
  const entry = registeredActions(repository.id).find(
    (action) => action.id === 'generate-message',
  );
  expect(entry?.label).toBe('Generate commit message');
  expect(entry?.disabled).toBe(true);
  await act(async () => usePalette.getState().setOpen(true));
  expect(
    await screen.findByRole('button', { name: /Generate commit message/ }),
  ).toBeDisabled();
});

it('runs from the shortcut while the message field holds focus', async () => {
  setup(configured);
  const user = userEvent.setup();
  mountApp();
  const message = await screen.findByLabelText('Commit message');
  await user.click(screen.getByRole('button', { name: 'Generate' }));
  await waitFor(() => expect(message).toHaveValue(generated.message));
  await user.clear(message);
  message.focus();
  expect(message).toHaveFocus();
  await act(async () => {
    fireEvent.keyDown(message, { key: 'g', metaKey: true, altKey: true });
  });
  await waitFor(() => expect(message).toHaveValue(generated.message));
});

it('fills an empty message field and states which source was used', async () => {
  setup(configured);
  mockCommand('ai_generate', () => ({
    ...generated,
    source: 'workingTree' as const,
    detail: 'compacted' as const,
  }));
  const user = userEvent.setup();
  mountApp();
  await screen.findByLabelText('Commit message');
  await user.click(screen.getByRole('button', { name: 'Generate' }));
  await waitFor(() =>
    expect(screen.getByLabelText('Commit message')).toHaveValue(
      generated.message,
    ),
  );
  expect(
    screen.getByText(
      'Generation summarized the unstaged working tree and compacted the large diff.',
    ),
  ).toBeVisible();
  expect(sourceNotice(generated)).toBeNull();
});

it('replaces a draft without asking, from the palette action as well', async () => {
  setup(configured);
  const user = userEvent.setup();
  mountApp();
  const message = await screen.findByLabelText('Commit message');
  await user.type(message, 'wip sidebar');
  await runAction('generate-message');
  await waitFor(() => expect(message).toHaveValue(generated.message));
  expect(
    screen.queryByText('Replace your draft with the generated message?'),
  ).not.toBeInTheDocument();
});

it('reports a failed request inline and leaves the draft alone', async () => {
  setup(configured);
  mockCommand('ai_generate', () => {
    throw {
      category: 'authentication',
      message: 'The endpoint rejected the API key. Check it in Settings.',
    };
  });
  const user = userEvent.setup();
  mountApp();
  const message = await screen.findByLabelText('Commit message');
  await user.type(message, 'wip');
  await user.click(screen.getByRole('button', { name: 'Generate' }));
  expect(await screen.findByRole('alert')).toHaveTextContent(
    'The endpoint rejected the API key. Check it in Settings.',
  );
  expect(message).toHaveValue('wip');
  expect(pendingActivity()).toEqual([]);
});

it('saves reasoning effort on change and validates reasoning budget on blur', async () => {
  const CUSTOM_BUDGET = 2048;
  setup(configured);
  mockCommand('ai_models', () => ['gpt-4o-mini']);
  const user = userEvent.setup();
  mountApp();
  await openAiPane(user);
  const effort = screen.getByLabelText('Reasoning effort');
  expect(effort).toHaveTextContent('Low');
  await user.click(effort);
  await user.click(await screen.findByRole('option', { name: 'Extra high' }));
  await waitFor(() =>
    expect(calls).toContainEqual({
      command: 'settings_set',
      args: {
        ...configured,
        ai: { ...configured.ai, reasoningEffort: 'xhigh' },
      },
    }),
  );
  const budget = screen.getByLabelText('Reasoning budget');
  await user.type(budget, 'abc');
  await user.tab();
  expect(await screen.findByRole('alert')).toHaveTextContent(
    'Enter a whole number of tokens.',
  );
  await user.click(effort);
  await user.click(await screen.findByRole('option', { name: 'Medium' }));
  await waitFor(() =>
    expect(callsFor('settings_set').at(-1)?.ai).toMatchObject({
      reasoningEffort: 'medium',
      reasoningBudget: null,
    }),
  );
  await user.clear(budget);
  await user.type(budget, '500');
  await user.tab();
  expect(await screen.findByRole('alert')).toHaveTextContent(
    'Enter a value between 1,024 and 131,072 tokens, or leave empty.',
  );
  await user.clear(budget);
  await user.type(budget, String(CUSTOM_BUDGET));
  expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  await user.tab();
  await waitFor(() =>
    expect(callsFor('settings_set').at(-1)?.ai).toMatchObject({
      reasoningEffort: 'medium',
      reasoningBudget: CUSTOM_BUDGET,
    }),
  );
  await user.clear(budget);
  await user.tab();
  await waitFor(() =>
    expect(callsFor('settings_set').at(-1)?.ai).toMatchObject({
      reasoningEffort: 'medium',
      reasoningBudget: null,
    }),
  );
});
