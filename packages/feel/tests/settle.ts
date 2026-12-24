/**
 * For the start of a test that runs for tens of seconds without yielding. Vitest gives up on a
 * message to its main process after 60 s, also when the answer is only waiting to be read, so
 * the one sent as the test began has to be answered before the worker blocks.
 */
export const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 1000))
