/**
 * Native platform bridge barrel — re-exports the domain modules under `./nativeBridge/`.
 * Internal cross-module helpers live in `./nativeBridge/internal.ts` and are intentionally
 * kept private to this package.
 */
export * from './nativeBridge/runtime';
export * from './nativeBridge/desktop';
export * from './nativeBridge/windowQuit';
export * from './nativeBridge/android';
export * from './nativeBridge/reminders';
export * from './nativeBridge/sync';
export * from './nativeBridge/githubSync';
export * from './nativeBridge/caldav';
export * from './nativeBridge/ioAndPublish';
export * from './nativeBridge/automation';
export * from './nativeBridge/extensions';
export * from './nativeBridge/aiAndSpeech';
export * from './nativeBridge/mediaAndSemantic';
export * from './nativeBridge/acp';
export * from './nativeBridge/remoteThreads';
export * from './nativeBridge/codeMode';
export * from './nativeBridge/gymPhotosAndImages';
export * from './nativeBridge/linkPreviews';
export * from './nativeBridge/offlineArchive';
