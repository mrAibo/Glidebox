/** First automatic update check after launch, once startup work has settled. */
export const INITIAL_UPDATE_CHECK_DELAY_MS = 5_000;

/**
 * The app often stays open in the tray for days. Automatic checks repeat on
 * this interval, and run when a window hidden for at least this long is shown.
 */
export const UPDATE_RECHECK_INTERVAL_MS = 6 * 60 * 60 * 1_000;

/**
 * In-app updates stay off until this fork publishes signed releases with its own
 * updater key; until then Settings links to the releases page instead.
 */
export const IN_APP_UPDATES_ENABLED = false;
