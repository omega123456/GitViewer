import { useEffect } from 'react';
import { usePalette } from '../stores/palette';
import { useBackend, warmFileSearch } from './query';
export const FILE_ROW_LIMIT = 50;
export function useIgnoredPreference() {
  const preference = usePalette((state) => state.ignored);
  const settings = useBackend('settings_get', {});
  return preference ?? settings.data?.searchIgnoredFiles ?? false;
}
export function useWarmFileSearch(repo: string) {
  const ignored = useIgnoredPreference();
  useEffect(() => {
    if (!repo) return;
    warmFileSearch({
      repo: repo,
      query: '',
      ignored: ignored,
      limit: FILE_ROW_LIMIT,
    }).catch(() => undefined);
  }, [repo, ignored]);
}
