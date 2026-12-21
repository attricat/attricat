import { concurrentFanOutSearches } from './constants';

// One search per blueprint, or per board column, would otherwise all reach
// the server at once.
let runningSearches = 0;
const waitingSearches: Array<() => void> = [];

// Hands the slot straight to the next waiting search so no new caller can take
// it in between.
const releaseSearch = () => {
  const next = waitingSearches.shift();
  if (next) next();
  else runningSearches -= 1;
};

/** Runs `search` once fewer than the allowed fan-out searches are running. */
export const limitedSearch = async <T>(
  signal: AbortSignal,
  search: () => Promise<T>,
): Promise<T> => {
  signal.throwIfAborted();
  if (runningSearches >= concurrentFanOutSearches)
    await new Promise<void>((resolve, reject) => {
      const start = () => {
        signal.removeEventListener('abort', cancel);
        resolve();
      };
      const cancel = () => {
        waitingSearches.splice(waitingSearches.indexOf(start), 1);
        reject(signal.reason);
      };
      waitingSearches.push(start);
      signal.addEventListener('abort', cancel, { once: true });
    });
  else runningSearches += 1;
  try {
    return await search();
  } finally {
    releaseSearch();
  }
};
