import { fileName } from './paths';

const ANY_RUN = '*';
const ANY_ONE = '?';
const PATH_SEPARATOR = '/';

interface Glob {
  pattern: string;
  text: string;
  crossesFolders: boolean;
}
interface StarBacktrack {
  patternAfterStar: number;
  textConsumed: number;
}

class GlobCursor {
  private patternIndex = 0;
  private textIndex = 0;
  private star: StarBacktrack | undefined;
  constructor(private readonly glob: Glob) {}
  hasTextLeft() {
    return this.textIndex < this.glob.text.length;
  }
  step() {
    const wanted = this.glob.pattern[this.patternIndex];
    if (wanted === ANY_RUN) return this.rememberStar();
    if (this.matchesCurrent(wanted)) return this.advanceBoth();
    return this.backtrackToStar();
  }
  finish() {
    const rest = this.glob.pattern.slice(this.patternIndex);
    return [...rest].every((character) => character === ANY_RUN);
  }
  private wildcardCovers(character: string | undefined) {
    if (this.glob.crossesFolders) return true;
    return character !== PATH_SEPARATOR;
  }
  private matchesCurrent(wanted: string | undefined) {
    const actual = this.glob.text[this.textIndex];
    if (wanted === ANY_ONE) return this.wildcardCovers(actual);
    return wanted === actual;
  }
  private rememberStar() {
    this.star = {
      patternAfterStar: this.patternIndex + 1,
      textConsumed: this.textIndex,
    };
    this.patternIndex += 1;
    return true;
  }
  private advanceBoth() {
    this.patternIndex += 1;
    this.textIndex += 1;
    return true;
  }
  private backtrackToStar() {
    const star = this.star;
    if (!star) return false;
    const starCanGrow = this.wildcardCovers(this.glob.text[star.textConsumed]);
    if (!starCanGrow) return false;
    star.textConsumed += 1;
    this.patternIndex = star.patternAfterStar;
    this.textIndex = star.textConsumed;
    return true;
  }
}

function matchesGlob(glob: Glob) {
  const cursor = new GlobCursor(glob);
  while (cursor.hasTextLeft()) {
    if (!cursor.step()) return false;
  }
  return cursor.finish();
}
function hasWildcard(filter: string) {
  return filter.includes(ANY_RUN) || filter.includes(ANY_ONE);
}
function containsText(text: string, needle: string) {
  return text.toLowerCase().includes(needle.toLowerCase());
}
function folderSuffixes(path: string) {
  const parts = path.split(PATH_SEPARATOR);
  return parts.map((_part, index) => parts.slice(index).join(PATH_SEPARATOR));
}
function matchesPathGlob(path: string, pattern: string) {
  return folderSuffixes(path.toLowerCase()).some((suffix) =>
    matchesGlob({ pattern: pattern, text: suffix, crossesFolders: false }),
  );
}
function matchesNameGlob(name: string, pattern: string) {
  return matchesGlob({
    pattern: pattern,
    text: name.toLowerCase(),
    crossesFolders: true,
  });
}
export function matchesNameFilter(name: string, filter: string) {
  const trimmed = filter.trim();
  if (!hasWildcard(trimmed)) return containsText(name, trimmed);
  return matchesNameGlob(name, trimmed.toLowerCase());
}
export function matchesPathFilter(path: string, filter: string) {
  const trimmed = filter.trim();
  if (!hasWildcard(trimmed)) return containsText(path, trimmed);
  const pattern = trimmed.toLowerCase();
  const spansFolders = pattern.includes(PATH_SEPARATOR);
  if (!spansFolders) return matchesNameGlob(fileName(path), pattern);
  return matchesPathGlob(path, pattern);
}
